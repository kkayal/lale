//! IR Generation - Converts the AST to Intermediate Representation
//!
//! This module implements the IR generator visitor that transforms the semantic AST
//! into the Lale IR, which serves as a platform-independent intermediate representation
//! suitable for execution by the interpreter and lowering to future backend targets.
//!
//! # Architecture
//!
//! The IR generation process:
//! 1. Create an `IrGenerator` with a reference to the AST and semantic analyzer
//! 2. Traverse the AST recursively, generating IR instructions
//! 3. Track variable bindings and generate code for expressions
//! 4. Return a complete `Module` containing all IR code
//!
//! # Design
//!
//! - Uses SSA form: each variable is assigned exactly once
//! - Maintains a symbol table mapping AST symbols to IR values
//! - Handles type conversions and unit tracking
//! - Generates code for expressions that produces IR values
//! - Generates code for statements that may modify control flow
//!
//! Quick navigation:
//!   line 114   — Constructor & setup (new, with_mode, with_mode_and_stdlib)
//!   line 163   — Scope helpers (push_scope, pop_scope)
//!   line 181   — Variable management (lookup_var, var_ptr, define_var)
//!   line 242   — Type/unit lookups (lookup_expr_type, lookup_expr_unit, etc.)
//!   line 349   — Optional type helpers (optional_struct_name, ensure_optional_struct, etc.)
//!   line 427   — Entry points (try_generate, try_generate_owned)
//!   line 572   — Stdlib loading (load_stdlib_into_module, etc.)
//!   line 838   — Statement dispatch (try_generate_stmt)
//!   line 985   — Variable definitions (try_generate_var_def)
//!   line 1098  — Assignment (try_generate_assign, try_generate_compound_assign)
//!   line 1396  — Function definitions (try_generate_fn_def)
//!   line 1539  — Unsafe decl & value-at assign (generate_unsafe_decl, generate_value_at_assign)
//!   line 1554  — Control flow (generate_if, generate_loop, generate_return, generate_exit_program)
//!   line 1855  — I/O (generate_stdout, generate_stderr, generate_debug, generate_stdin)
//!   line 2061  — Error stack (generate_add_error, generate_drain_errors, generate_alert)
//!   line 2085  — Expression dispatch (try_generate_expr, try_generate_expr_with_resolved_type)
//!   line 2512  — Binary/unary operations (generate_binary_op, generate_unary_expr, generate_unary_op)
//!   line 2771  — Pointer operations (generate_pointer_to, generate_value_at)
//!   line 2915  — Type conversion (generate_type_conversion)
//!   line 3037  — Literals (int, uint, float, hex, char, bool, string)
//!   line 3204  — Function calls (generate_fn_call_expr)
//!   line 3550  — Type helpers (type_name_to_ir_type, type_string_to_ir_type, etc.)
//!   line 3917  — Array operations (compute_array_offset, get_array_element_type, etc.)
//!   line 4008  — Type constructor (generate_type_constructor)
//!   line 4112  — Array initialization/literals (initialize_array_from_literal, generate_array_literal, etc.)

use crate::ast::Spanned;
use crate::ast::definitions::{
  AddErrorStmt, AlertStmt, AlignmentMode, AllocateExpr, ArrayIndex, ArrayLiteral, AssertStmt,
  AssignStmt, AttachedComments, BaseType, BinaryExpr, BinaryLiteral, BinaryOp, BoolLiteral,
  CharLiteral, CompilerConstKind, CompoundAssignStmt, CompoundOp, ConversionExpr, DebugStmt,
  EnumDefStmt, ExitProgramStmt, Expr, FloatLiteral, FnCall, FnDefStmt, FnSignatureStmt,
  FormatClause, FormatKind, FormatModifierKind, GrowStmt, HexLiteral, IdentifierExpr, IfStmt,
  IntLiteral, LexiconAssignStmt, LexiconLiteral, LexiconRemoveStmt, LogStmt, LoopStmt, MatchStmt,
  MemberAccess, MissingCodeStmt, PaddingMode, Program, ReleaseStmt, ReturnStmt, ReturnTypeKind,
  ShrinkStmt, SignMode, SourceLocation, StderrStmt, StdinStmt, StdoutStmt, Stmt, StringLiteral,
  StringPart, SwitchCase, SwitchPattern, SwitchPatternField, SwitchStmt, TypeDefStmt, TypeName,
  TypeOwnership, UintLiteral, UnaryExpr, UnaryOp, ValueAtAssignStmt, VarDefStmt, WhenStmt,
};
use crate::error::{CompileError, CompileResult, IrGenError};
use crate::output_format::{
  ALIGN_SHIFT, HAS_GROUP_BIT, HAS_LIMIT_BIT, HAS_PLACES_BIT, HAS_SIGNIFICANT_BIT,
  PADDING_ZEROS_BIT, SIGN_SHIFT, SUMMARY_BIT,
};
use crate::semantic_analysis::ConstValue;
use crate::semantic_analysis::VarScope;
use crate::semantic_analysis::const_eval::{
  EvalResult, fold_abs, fold_binary_op, fold_bit_not, fold_concat, fold_neg, operator_fold,
};
use crate::semantic_analysis::expression_analysis::ExpressionAnalyzer;
use crate::semantic_analysis::type_compatibility::{
  ReferenceTargetKind, ReferenceWrapperKind, TypeChecker, TypeInference, is_array_type_str,
  is_lexicon_type_str, is_lexicon_type_str_through_reference, lexicon_type_parts,
  parse_reference_wrapper, reference_lexicon_type_parts, reference_target_kind,
};
use crate::semantic_analysis::{TypeCategory, TypeValidator};
use pest::Parser;

/// Compile-time flags or a runtime `u32` flags value. The latter is used inside
/// generated enum formatter helpers, which are shared by every format clause.
#[derive(Clone, Copy)]
enum FormatFlagsIr {
  Const(u32),
  Value(ValueId),
}

/// Runtime format specification threaded through recursive formatting (LDP-0014).
///
/// `flags` holds the compile-time choices (format kind, alignment, padding,
/// sign, presence bits, summary). The optional values are the computed `u32`
/// parameters, evaluated once per clause.
#[derive(Clone, Copy)]
struct FormatSpecIr {
  flags: FormatFlagsIr,
  width: Option<ValueId>,
  places: Option<ValueId>,
  significant: Option<ValueId>,
  limit: Option<ValueId>,
  group: Option<ValueId>,
}

impl FormatSpecIr {
  fn default_spec() -> Self {
    Self {
      flags: FormatFlagsIr::Const(0),
      width: None,
      places: None,
      significant: None,
      limit: None,
      group: None,
    }
  }

  /// `Some(bool)` when the summary flag is a compile-time constant, `None` when
  /// the flags arrive as a runtime parameter (inside a generated enum helper).
  fn summary_state(&self) -> Option<bool> {
    match self.flags {
      FormatFlagsIr::Const(flags) => Some(flags & SUMMARY_BIT != 0),
      FormatFlagsIr::Value(_) => None,
    }
  }
}

/// Output destination for write/warn statements.
#[derive(Clone, Copy)]
enum OutputDest {
  Stdout,
  Stderr,
}

/// Where a returned dynamic array's payload lives (LDP-0003 §3.1.2).
enum DynamicArrayReturnSource {
  /// A local slot (including a by-value parameter): the payload transfers to the
  /// caller with no copy, and the callee's cleanup must not release it.
  Local(ValueId),
  /// A global or imported global: static/shared storage is never moved-from and
  /// must never reach the heap deallocator, so the return materialises a heap
  /// copy.
  Global,
  /// A value that only borrows buffers owned elsewhere — an array element, a
  /// rectangular row (`m[i]`), or a struct field. Its owner keeps the payload,
  /// so the return materialises a heap copy (LDP-0003 §3.1.2).
  Borrowed,
  /// An rvalue this frame already owns (for example a call result): it moves out
  /// as-is.
  OwnedRvalue,
}

/// Name of the hidden IR global that records the uptime of the most recently
/// emitted log statement, used to compute the delta column. It is initialized to
/// `u64::MAX` (the "never logged" sentinel) and updated on every emitted log.
const LOG_LAST_UPTIME_GLOBAL: &str = "__lale_log_last_uptime";

/// Prefix of the load-time initialisation function merged from a non-root
/// module. The root `main` calls every such function, in merge (dependency)
/// order, before its own top-level code so module-level lexicon globals exist
/// before any code reads them (LDP-0005 §2, criterion 27).
const MODULE_INIT_PREFIX: &str = "__lale_module_init_";

/// A variant's payload fields, as `(variant name, discriminant, fields)`, where a
/// field is its variant field index and IR type (T-044).
type EnumVariantFields = Vec<(String, usize, Vec<(u32, IrType)>)>;

/// Where a resize target's descriptor lives (LDP-0003 §2.1.8).
struct ResizeTarget {
  /// Address of the descriptor words (the variable slot, a jagged row inside an
  /// outer payload, or an unowned copy of a struct field).
  descriptor: ValueId,
  /// The target array's declared IR type.
  array_type: IrType,
  /// Set for a struct field: the containing value must be rebuilt after the
  /// descriptor changes (the aggregate-field rule).
  field: Option<ResizeFieldCommit>,
}

/// The containing struct of a field resize target.
///
/// The field is replaced in the parent *value* and every ancestor is rebuilt
/// before the root is stored back, so a resize commits through the same value
/// path an assignment uses (LDP-0003 §2.1.8).
struct ResizeFieldCommit {
  /// Where the rebuilt root value is stored (a variable slot or a reference
  /// target).
  store_ptr: ValueId,
  /// The value that contains the resized field.
  parent_value: ValueId,
  /// `(parent value, struct name, field index)`, root first, above
  /// `parent_value`. Empty for a direct field of `store_ptr`.
  ancestors: Vec<(ValueId, String, u32)>,
  struct_name: String,
  field_index: u32,
}

/// An evaluated resize initialiser.
///
/// `Skip` is the `nothing` case: the grow is skipped and nothing is evaluated
/// further. `Present` is an owned descriptor in a fresh slot; its elements are
/// moved into the target and its buffer is released afterwards.
enum ResizeInitializer {
  Skip,
  Present { slot: ValueId, array_type: IrType },
}

/// Where an element-wise array operation takes one operand per iteration
/// (LDP-0003 §3.7).
#[derive(Debug, Clone, Copy)]
enum ElementSource {
  /// The payload pointer of an array operand: one element per iteration.
  Array(ValueId),
  /// A loop-invariant scalar (scalar × array).
  Scalar(ValueId),
}

/// A resolved array operand: the address of its descriptor and its array type.
/// `None` means the expression is not an array (a scalar operand, or a scalar
/// literal).
type ResolvedArrayOperand = Option<(ValueId, IrType)>;

use crate::ir::builder::IrBuilder;
use crate::ir::function::Linkage;
use crate::ir::types::IrType;
use crate::ir::values::{BlockId, GlobalId, ValueId};
use crate::ir::{Constant, FfiReturnMode, FfiReturnShape, FfiReturnSpec, Instruction, Module};
use crate::semantic_analysis::SqliteSymbolManager;
use std::collections::HashMap;
use std::collections::HashSet;

/// Represents a variable's storage location and type information.
#[derive(Debug, Clone)]
struct VarInfo {
  /// The allocation (pointer to stack space).
  /// For global variables, this holds the GlobalAddr ValueId valid in the defining function.
  allocation: ValueId,
  /// The type of the variable
  var_type: IrType,
  /// For global-scope variables: the IR GlobalId, accessible from any function via GlobalAddr.
  /// For local variables: None.
  global_id: Option<GlobalId>,
}

/// Represents the layout of a type (field names and offsets).
#[derive(Debug, Clone)]
struct TypeLayout {
  /// Field names in order
  field_names: Vec<String>,
  /// Type of each field
  field_types: Vec<IrType>,
  /// Physical unit of each field (None if unitless)
  field_units: Vec<Option<String>>,
}

/// Pure mapping from a source `BaseType` to an `IrType`. Carries no generator
/// state, so it is reusable and directly testable.
pub fn base_type_to_ir_type_free(base_type: &BaseType) -> IrType {
  match base_type {
    BaseType::U8 => IrType::U8,
    BaseType::I8 => IrType::I8,
    BaseType::U16 => IrType::U16,
    BaseType::I16 => IrType::I16,
    BaseType::U32 => IrType::U32,
    BaseType::I32 => IrType::I32,
    BaseType::U64 => IrType::U64,
    BaseType::I64 => IrType::I64,
    BaseType::F16 => IrType::F16,
    BaseType::F32 => IrType::F32,
    BaseType::F64 => IrType::F64,
    BaseType::Bool => IrType::Bool,
    BaseType::Text => IrType::struct_ref("text"),
    BaseType::Byte => IrType::Byte,
    BaseType::Char => IrType::Char,
    BaseType::Pointer => IrType::raw_ptr(),
    BaseType::Function => IrType::fn_type(Vec::new(), IrType::Void),
    BaseType::Custom(name) => IrType::struct_ref(name),
  }
}

/// Pure mapping from a source `TypeName` to an `IrType` (LDP-0003).
///
/// The array form maps to `IrType::DynamicArray` with the element and **rank
/// only**. Extents are values, not part of the type, so they are never folded in
/// — `array of i32 of 5 elements` and `array of i32` are the same type (§2.1.1,
/// §2.1.10, §2.1.12). The fixed `[N x T]` IR type survives only for `inline`
/// struct fields, which `inline_field_ir_type` builds.
pub fn type_name_to_ir_type_free(type_name: &TypeName) -> IrType {
  let mut ty = if let Some(signature) = &type_name.function_signature {
    let params = signature
      .parameters
      .iter()
      .map(|param| type_name_to_ir_type_free(&param.type_name))
      .collect();
    let ret = match &signature.return_type.kind {
      ReturnTypeKind::Nothing => IrType::Void,
      ReturnTypeKind::Type(ret) => type_name_to_ir_type_free(ret),
    };
    IrType::fn_type(params, ret)
  } else if let Some(element) = &type_name.array_element {
    // Rank is part of the type; the count is not.
    let element_ir = type_name_to_ir_type_free(element);
    IrType::dynamic_array(element_ir, type_name.rank.max(1))
  } else if let Some(value) = &type_name.lexicon_value {
    // Lexicon descriptor (LDP-0005 §3.7): both the key and value types are
    // carried in the IR type. 1.0.0 semantics restricts the key to `text`.
    let key_ir = match &type_name.lexicon_key {
      Some(key) => type_name_to_ir_type_free(key),
      None => IrType::struct_ref("text"),
    };
    let value_ir = type_name_to_ir_type_free(value);
    IrType::lexicon(key_ir, value_ir)
  } else {
    base_type_to_ir_type_free(&type_name.base_type)
  };

  for _ in 0..type_name.optional_depth {
    ty = IrType::optional(ty);
  }
  // A reference is a non-owning value pointing at a descriptor copy of the
  // wrapped type (LDP-0003 §3.1.4). `view of T` stays gated in semantic
  // analysis, so reaching here with a view is an invariant violation handled by
  // the semantic gate rather than a silent fallback.
  match type_name.ownership {
    TypeOwnership::Owned => ty,
    TypeOwnership::Ref { .. } => IrType::reference(ty),
    TypeOwnership::View { .. } => ty,
  }
}

/// Fixed `[N x T]` IR type of an `inline` field (LDP-0003 §3.2.1). Inline fields
/// carry compile-time extents and have no descriptor; the extent is part of the
/// field's byte layout, not of the dynamic-array type.
pub fn inline_field_ir_type(type_name: &TypeName) -> IrType {
  let mut base = match &type_name.array_element {
    Some(element) => type_name_to_ir_type_free(element),
    None => type_name_to_ir_type_free(type_name),
  };
  for dim_expr in type_name.array_dimensions.iter().rev() {
    let size = match dim_expr {
      Expr::UintLiteral(lit) => lit.value,
      Expr::IntLiteral(lit) => lit.value as u64,
      _ => ice!("inline array extent must be a compile-time constant (LDP-0003 §3.2.1)"),
    };
    base = IrType::array(base, size);
  }
  base
}

/// Returns true if a test case should run under the active `--filter` patterns.
/// An empty pattern list (no filter) matches everything. A pattern containing
/// `/` (matching the `Pass: suite / case` output format) matches a substring of
/// the full `suite/case` path; any other pattern matches a substring of the
/// suite name or the case name. A case runs if ANY pattern matches.
fn test_case_matches(suite: &str, case: &str, filters: &[String]) -> bool {
  if filters.is_empty() {
    return true;
  }
  let full = format!("{}/{}", suite, case);
  filters.iter().any(|pattern| {
    if pattern.contains('/') {
      full.contains(pattern)
    } else {
      suite.contains(pattern) || case.contains(pattern)
    }
  })
}

/// Generates IR from an AST.
pub struct IrGenerator<'a> {
  /// The IR builder used for constructing IR
  builder: IrBuilder,
  /// Stack of scopes for variable tracking.
  /// Each scope is a HashMap from variable name to VarInfo (allocation + type).
  /// The first entry is the global scope; a new entry is pushed per function
  /// (including the synthetic `main`) and popped when that function ends.
  /// Lale has exactly two scope levels (global + function-local), so block
  /// bodies (`if`/`when`/`match`/`switch`/`loop`) do not push scopes.
  scope_stack: Vec<HashMap<String, VarInfo>>,
  /// Stack of loop contexts for break/continue handling.
  /// Each entry contains the loop exit block for that loop level.
  loop_stack: Vec<BlockId>,
  /// Stack of loop headers for rewind handling.
  /// Each entry contains the loop header block for that loop level.
  /// Parallel to loop_stack, pushed/popped in sync.
  loop_header_stack: Vec<BlockId>,
  /// Reference to the symbol manager for type lookups
  symbol_manager: Option<&'a crate::semantic_analysis::SqliteSymbolManager>,
  /// Current function name (for __function__ compiler constant)
  current_function: Option<String>,
  /// The current function's database-qualified name, used to look up the
  /// Qualified function name used by the symbol database while generating a
  /// user-defined function body, so the stack-lowering flag stored per variable
  /// can be queried (LDP-0003 §6.1.3). `None` outside a user-defined function.
  current_fn_db_name: Option<String>,
  /// Current function return type (for optional wrapping in returns)
  current_return_type: Option<IrType>,
  /// The shared epilogue block (single cleanup path for all returns).
  current_epilogue: Option<BlockId>,
  /// Alloca that carries the return value across the branch to the epilogue.
  current_return_slot: Option<ValueId>,
  /// Type layouts: maps type name to field information
  type_layouts: HashMap<String, TypeLayout>,
  /// Set of enum type names (used to dispatch debug formatting)
  enum_types: std::collections::HashSet<String>,
  /// Maps enum type name to list of (variant_name, discriminant_index)
  enum_variants: HashMap<String, Vec<(String, usize)>>,
  /// Mode: "main" for executable, "lib" for library (no main function wrapper)
  mode: String,
  /// When generating a non-root user module, the qualifier prefix for its
  /// globals (the module file name, e.g. `math.lale`), so two modules exporting
  /// the same name produce distinct globals (`@math.lale.e` vs `@physics.lale.e`).
  /// `None` for the root module and for the stdlib (whose globals stay unqualified).
  module_qualifier: Option<String>,
  /// Standard library inclusion level
  stdlib: crate::config::StdlibLevel,
  /// True when generating code inside a user-defined function
  /// (as opposed to top-level code in the synthetic main).
  /// Used to distinguish global-scope definitions from function-local ones.
  in_user_function: bool,
  /// Debug mode flag from compiler options. Controls `#debug` compiler constant.
  is_debug: bool,
  /// Whether integer arithmetic traps on overflow by default. When false
  /// (`--unchecked_overflow`), integer `+`/`-`/`*`/neg wrap like the IR's
  /// canonical wrapping semantics.
  checked_overflow: bool,
  /// Execution mode: false = run (default), true = test. Controls the `#mode`
  /// compile-time constant and gates top-level user code vs test suites.
  test_mode: bool,
  /// Optional `lale test --filter <pattern>` list. When non-empty, only test
  /// suites/cases matching any of the patterns are emitted into the IR; all
  /// others are skipped at code-generation time (semantic analysis still
  /// validates them).
  test_filter: Vec<String>,
  /// True while generating the body of a `test case`. Used to make `assert`
  /// report-and-continue in test mode instead of aborting.
  in_test_case: bool,
  /// When generating a test suite, the `suite::` prefix used to mangle suite
  /// globals/functions so they don't collide with module globals of the same
  /// name. `None` outside test suites.
  suite_scope_name: Option<String>,
  /// Suite-scope globals (mangled `suite::name`) whose text data must be freed at
  /// program exit. They live in the popped suite scope rather than the global
  /// scope, so `emit_global_text_auto_free` walks this list in addition to the
  /// global scope.
  suite_globals: Vec<(GlobalId, IrType)>,
  /// Stack of "sibling-defined" variable-name sets, one per open control-flow
  /// construct. When a `var` is defined in a sibling branch (already defined in
  /// a previous branch of the same construct), `try_generate_var_def` reuses the
  /// existing slot instead of allocating a second one (the definite-assignment
  /// join already happened in semantic analysis).
  sibling_defined: Vec<std::collections::HashSet<String>>,
  /// Whether to emit ANSI color/formatting codes in output.
  use_color: bool,
  /// When true, redirect program diagnostics (`log`/`warn`/`debug`/`alert`)
  /// from stderr to stdout, so a single captured stream preserves program order.
  redirect_diagnostics_to_stdout: bool,
  /// Allocas of text-typed local variables that have been returned or otherwise
  /// transferred (stored in a global, passed to a function that takes ownership).
  /// The auto-free pass skips these variables.
  consumed_text_allocas: HashSet<ValueId>,
  /// Storage addresses of `switch` payload bindings. A binding aliases the
  /// enum's own payload field and writes through to it (T-044), so the frame
  /// cleanup must not release what the enum still owns.
  borrowed_bindings: HashSet<ValueId>,
  /// Allocas whose str *data* transfers to the caller but whose alloca wrapper
  /// is temporary and should still be reclaimed at function exit (e.g. a local
  /// `str` variable returned by value).
  transferred_text_data: HashSet<ValueId>,
  /// Names of `ref` parameters (views of caller variables, never freed here).
  /// By-value `str` parameters are deep-copied and freed at exit like locals.
  param_names: HashSet<String>,
  /// On-exit statements collected during function body generation.
  /// Emitted before every return and at end-of-function, in registration order.
  on_exit_stmts: Vec<Stmt>,
  /// Values produced while generating the current statement that own heap data
  /// but have not yet been moved into storage. The end of the statement releases
  /// them (LDP-0003 §3.1.2). Entries below the innermost frame's watermark were
  /// produced by an enclosing statement, which is responsible for releasing them.
  statement_temporaries: Vec<(ValueId, IrType)>,
  /// One entry per open statement: the `statement_temporaries` watermark and the
  /// block the statement started in. A temporary is registered only when it is
  /// defined in that block, because a value created inside a conditional branch
  /// may never execute while the statement's continuation still runs.
  statement_temp_frames: Vec<(usize, Option<BlockId>)>,
  /// Cleanup frames of the enclosing partial copy while an expression is being
  /// generated inside it (a literal element or a fill seed). A copy reached
  /// through expression generation merges these frames, so a failure inside a
  /// nested call releases the enclosing payloads (LDP-0003 Annex B). Empty
  /// outside such an expression.
  copy_frames: Vec<CopyCleanup>,
  /// Nesting depth of an output-formatting operation that owns the per-print
  /// binary label state (T-059). Only the outermost formatter resets the state
  /// and releases its dedup table.
  binary_format_depth: usize,
  /// The format specification currently in force (LDP-0014). Recursive
  /// composite/array/lexicon/enum formatting reads it; default rendering uses
  /// `FormatSpecIr::default_spec()`.
  format_spec: FormatSpecIr,
}

/// One frame of a partially built copy that must be released if a deeper
/// allocation fails (LDP-0003 Z3.17).
///
/// A copy allocates its buffers first and each owning member afterwards, so a
/// failure inside a member's copy leaves the enclosing frames' payloads — and
/// the members already built — allocated. Recording each frame lets the failure
/// path release them before the abort, innermost first: a member is only stored
/// into its parent after its own copy has succeeded, so the reverse order can
/// never double-free.
#[derive(Clone)]
enum CopyCleanup {
  /// A dynamic-array payload with the elements already stored in it.
  Elements {
    /// The destination payload: the elements copied so far live here.
    payload: ValueId,
    /// How many elements have already been stored, as an `i64` value. It is the
    /// progress at the point where a deeper allocation can fail, so it must be a
    /// value in scope there rather than a slot read at failure time.
    count: ValueId,
    /// The element type, which decides how each copied element is destroyed.
    element: IrType,
    /// Whether the payload lives in a frame slot (LDP-0003 §6.1.3). The frame
    /// reclaims the slot, so the failure cleanup must destroy the elements it
    /// holds but must not free the payload as a heap buffer.
    payload_is_stack: bool,
  },
  /// An owning aggregate value already copied (a struct field, or a value stored
  /// by a nested copy). The failure path releases its heap buffers.
  Value { value: ValueId, ty: IrType },
}

/// The copy-on-capture snapshot of a stored lexicon receiver (LDP-0005 §2.2.1,
/// criterion 10, criterion 49). `slot` holds the copied descriptor for the
/// lookup; `copy` is the value registered on the failure-path cleanup stack and
/// released on the normal path before the slot is destroyed.
#[derive(Clone, Copy)]
struct LexiconReadSnapshot {
  slot: ValueId,
  copy: ValueId,
}

/// How a function-local array initialiser qualifies for the count-never-changes
/// stack lowering (LDP-0003 §6.1.3).
#[derive(Clone, Copy, PartialEq, Eq)]
enum StackArrayPlan {
  /// A literal or fill clause whose shape folds to a compile-time constant.
  Literal,
  /// A `.dimensions` result, whose count is the operand's rank.
  Dimensions,
}

impl<'a> IrGenerator<'a> {
  /// Create a new IR generator in "main" mode (executable).
  pub fn new(module_name: impl Into<String>) -> Self {
    Self::with_mode(module_name, "main")
  }

  /// Create a new IR generator with specified mode.
  /// mode: "main" for executable (generate main wrapper), "lib" for library
  pub fn with_mode(module_name: impl Into<String>, mode: &str) -> Self {
    Self::with_mode_and_stdlib(module_name, mode, crate::config::StdlibLevel::Full)
  }

  /// Create a new IR generator with specified mode and stdlib level.
  pub fn with_mode_and_stdlib(
    module_name: impl Into<String>,
    mode: &str,
    stdlib: crate::config::StdlibLevel,
  ) -> Self {
    Self::with_mode_stdlib_and_module(module_name, mode, stdlib, None)
  }

  /// Create an IR generator using a pre-existing module (already populated
  /// with builtins types). Used when the stdlib is loaded before user code.
  pub fn with_module_and_stdlib(
    module: Module,
    mode: &str,
    stdlib: crate::config::StdlibLevel,
  ) -> Self {
    Self::with_mode_stdlib_and_module(module.name.clone(), mode, stdlib, Some(module))
  }

  /// Shared constructor. If `existing_module` is provided, it's used instead
  /// of creating a new one via `IrBuilder::new()`.
  fn with_mode_stdlib_and_module(
    module_name: impl Into<String>,
    mode: &str,
    stdlib: crate::config::StdlibLevel,
    existing_module: Option<Module>,
  ) -> Self {
    let builder = if let Some(module) = existing_module {
      IrBuilder::with_module(module)
    } else {
      IrBuilder::new(module_name)
    };

    // Seed type layouts from the module's struct definitions (the single source
    // of truth). In the normal pipeline, builtins.lale — loaded into the module
    // before this generator is created — provides `str` and any other builtins/
    // stdlib types. User-defined types are added during generation.
    let type_layouts: HashMap<String, TypeLayout> = builder
      .module()
      .structs
      .iter()
      .map(|s| {
        (
          s.name.clone(),
          TypeLayout {
            field_names: s.fields.iter().map(|(n, _)| n.clone()).collect(),
            field_types: s.fields.iter().map(|(_, t)| t.clone()).collect(),
            field_units: s.field_units.clone(),
          },
        )
      })
      .collect();

    IrGenerator {
      builder,
      scope_stack: vec![HashMap::new()], // Start with global scope
      loop_stack: Vec::new(),
      loop_header_stack: Vec::new(),
      symbol_manager: None,
      current_function: None,
      current_fn_db_name: None,
      current_return_type: None,
      current_epilogue: None,
      current_return_slot: None,
      type_layouts,
      enum_types: std::collections::HashSet::new(),
      enum_variants: HashMap::new(),
      mode: mode.to_string(),
      module_qualifier: None,
      stdlib,
      in_user_function: false,
      is_debug: true,
      checked_overflow: true,
      test_mode: false,
      test_filter: Vec::new(),
      in_test_case: false,
      suite_scope_name: None,
      suite_globals: Vec::new(),
      sibling_defined: Vec::new(),
      use_color: true,
      redirect_diagnostics_to_stdout: false,
      consumed_text_allocas: HashSet::new(),
      borrowed_bindings: HashSet::new(),
      transferred_text_data: HashSet::new(),
      param_names: HashSet::new(),
      on_exit_stmts: Vec::new(),
      statement_temporaries: Vec::new(),
      statement_temp_frames: Vec::new(),
      copy_frames: Vec::new(),
      binary_format_depth: 0,
      format_spec: FormatSpecIr::default_spec(),
    }
  }

  /// Disable ANSI color/formatting codes in debug and output formatting.
  pub fn set_no_color(&mut self, no_color: bool) {
    self.use_color = !no_color;
  }

  /// Redirect program diagnostics (`log`/`warn`/`debug`/`alert`) to stdout
  /// instead of stderr, so a single captured stream preserves program order.
  pub fn set_redirect_diagnostics_to_stdout(&mut self, enabled: bool) {
    self.redirect_diagnostics_to_stdout = enabled;
  }

  /// The destination stream for program diagnostics (`log`/`warn`/`debug`/`alert`).
  /// Normally stderr; stdout when `--redirect-diagnostics-to-stdout` is set.
  fn diagnostic_dest(&self) -> OutputDest {
    if self.redirect_diagnostics_to_stdout {
      OutputDest::Stdout
    } else {
      OutputDest::Stderr
    }
  }

  /// Restrict emitted test suites/cases to those matching any of `filters`
  /// (the repeatable `lale test --filter <pattern>` option). An empty list runs
  /// everything.
  pub fn set_test_filter(&mut self, filters: Vec<String>) {
    self.test_filter = filters;
  }

  /// Set the qualifier prefix for this module's globals (used when generating a
  /// non-root user module so same-named exports across modules stay distinct).
  pub fn set_module_qualifier(&mut self, qualifier: impl Into<String>) {
    self.module_qualifier = Some(qualifier.into());
  }

  /// ANSI bold-on, or empty when colors are disabled.
  fn a_bold(&self) -> &'static str {
    if self.use_color { "\x1b[1m" } else { "" }
  }
  /// ANSI cyan, or empty when colors are disabled.
  fn a_cyan(&self) -> &'static str {
    if self.use_color { "\x1b[36m" } else { "" }
  }
  /// ANSI reset, or empty when colors are disabled.
  fn a_reset(&self) -> &'static str {
    if self.use_color { "\x1b[0m" } else { "" }
  }
  /// Reset bold, keep cyan: "\x1b[0m\x1b[36m" or empty.
  fn a_rst_bold(&self) -> &'static str {
    if self.use_color {
      "\x1b[0m\x1b[36m"
    } else {
      ""
    }
  }
  /// ANSI red, or empty.
  fn a_red(&self) -> &'static str {
    if self.use_color { "\x1b[31m" } else { "" }
  }
  /// ANSI yellow, or empty.
  fn a_yellow(&self) -> &'static str {
    if self.use_color { "\x1b[33m" } else { "" }
  }

  /// Push a new scope onto the scope stack.
  fn push_scope(&mut self) {
    self.scope_stack.push(HashMap::new());
  }

  /// Pop the current scope from the scope stack.
  fn pop_scope(&mut self) {
    if self.scope_stack.len() > 1 {
      self.scope_stack.pop();
    }
  }

  /// Emit `__lale_free` calls for all local variables in the current
  /// function scope that haven't been returned or otherwise transferred.
  /// Parameters and consumed (returned) str allocas are skipped.
  ///
  /// Frees string data first (via the `.ptr` field), then releases the payloads
  /// dynamic arrays own, then frees every stack slot (alloca) in the frame —
  /// mirroring how an AOT backend reclaims a whole stack frame on return.
  fn emit_auto_free(&mut self) {
    self.emit_text_data_auto_free();
    self.emit_dynamic_array_auto_destroy();

    // Third pass: free every stack slot (alloca) in this function's frame.
    // All allocas are hoisted to the entry block, so this is the whole frame.
    // Consumed (returned/transferred) allocas are skipped.
    let allocas = self.collect_function_allocas();
    for alloca in allocas {
      if !self.consumed_text_allocas.contains(&alloca) {
        self
          .builder
          .call_void_named("__lale_free_pointer", vec![alloca]);
      }
    }
  }

  /// Emit `Destroy` for every local dynamic array in scope.
  ///
  /// A dynamic array owns the buffer its descriptor points at, so the buffer is
  /// released before the frame's allocas are freed (LDP-0003 §4.2.4). Only the
  /// innermost scope is considered — the function frame or test case being left;
  /// globals live in the global scope and their lifetime is the program's, so
  /// reclaiming them is a separate pass. Parameters are caller-owned and are
  /// skipped.
  fn emit_dynamic_array_auto_destroy(&mut self) {
    // Collect first: emitting instructions needs `&mut self`.
    let mut candidates: Vec<(ValueId, IrType)> = Vec::new();
    if let Some(scope) = self.scope_stack.last() {
      for (name, info) in scope {
        if info.global_id.is_some()
          || self.param_names.contains(name)
          || self.borrowed_bindings.contains(&info.allocation)
        {
          continue;
        }
        if self.type_owns_dynamic_array(&info.var_type) {
          candidates.push((info.allocation, info.var_type.clone()));
        }
      }
    }
    for (slot, ty) in candidates {
      self.emit_owned_value_destroy(slot, &ty);
    }
  }

  /// Emit destruction of every dynamic-array payload owned by the storage at
  /// `addr` whose type is `ty`, recursing through struct fields and optional
  /// payloads (LDP-0003 §2.1.8, §3.1.2).
  ///
  /// A bare descriptor or an optional one is destroyed at its own address: a
  /// struct's descriptor field is laid out as words at its ABI offset. A struct
  /// with owning fields is loaded and its fields destroyed in registers instead
  /// — see `emit_register_value_destroy` — which does not depend on how the
  /// interpreter materialises a field.
  ///
  /// `text` / `binary` data is freed by the separate text pass, and a reference
  /// owns nothing, so neither is visited here.
  fn emit_owned_value_destroy(&mut self, addr: ValueId, ty: &IrType) {
    match ty {
      IrType::DynamicArray { .. } => self.emit_dynamic_array_destroy(addr, ty.clone()),
      // The lexicon destructor needs the value type to release each entry's
      // key and value. `addr` is the descriptor slot the lexicons own.
      IrType::Lexicon { .. } => self.builder.destroy(addr, ty.clone()),
      IrType::Optional(inner) if matches!(inner.as_ref(), IrType::DynamicArray { .. }) => {
        self.emit_optional_dynamic_array_destroy(addr, inner);
      }
      _ if self.type_owns_dynamic_array(ty) => {
        let value = self.builder.load(addr, ty.clone());
        self.emit_register_value_destroy(value, ty);
      }
      _ => {}
    }
  }

  /// Destroy the array payloads reachable from an in-register aggregate value.
  ///
  /// A descriptor value is materialised in its own slot first, so the same
  /// address-based destructor and element loop run as for a stored array.
  fn emit_register_value_destroy(&mut self, value: ValueId, ty: &IrType) {
    match ty {
      IrType::DynamicArray { .. } => {
        let slot = self.builder.alloca(ty.clone());
        self.builder.store(value, slot);
        self.emit_dynamic_array_destroy(slot, ty.clone());
      }
      IrType::Lexicon { .. } => {
        let slot = self.builder.alloca(ty.clone());
        self.builder.store(value, slot);
        self.builder.destroy(slot, ty.clone());
      }
      IrType::Optional(inner) if matches!(inner.as_ref(), IrType::DynamicArray { .. }) => {
        let slot = self.builder.alloca(ty.clone());
        self.builder.store(value, slot);
        self.emit_optional_dynamic_array_destroy(slot, inner);
      }
      IrType::Optional(inner) => {
        let struct_name = self.ensure_optional_struct(inner);
        let present = self
          .builder
          .extract_field(value, &struct_name, 0, IrType::Bool);
        let destroy_block = self.builder.create_block("destroy.reg_optional");
        let exit = self.builder.create_block("destroy.reg_optional.exit");
        self.builder.cond_br(present, destroy_block, exit);
        self.builder.position_at(destroy_block);
        let payload = self
          .builder
          .extract_field(value, &struct_name, 1, inner.as_ref().clone());
        self.emit_register_value_destroy(payload, inner);
        self.builder.br(exit);
        self.builder.position_at(exit);
      }
      IrType::Struct { name } if self.enum_variants.contains_key(name) => {
        // An enum's payload belongs to its **active** variant, so the destructor
        // dispatches on the discriminant. Only array payloads are handled here;
        // `text` data is released by the separate text pass, as it is for every
        // other aggregate (T-044).
        let enum_name = name.clone();
        let cases: EnumVariantFields = self
          .enum_variant_payload_fields(&enum_name)
          .into_iter()
          .map(|(variant, index, fields)| {
            let owning: Vec<(u32, IrType)> = fields
              .into_iter()
              .filter(|(_, field_ty)| self.type_owns_dynamic_array(field_ty))
              .collect();
            (variant, index, owning)
          })
          .filter(|(_, _, owning)| !owning.is_empty())
          .collect();
        if cases.is_empty() {
          return;
        }
        // Read the payload through the **active variant** (T-044): spill the
        // enum value into its word slot, load the slot as the variant struct in
        // each case, and extract by the variant field index. Indexing the flat
        // slot directly would need the field's byte offset converted to a word
        // (a `text` spans three words), and the variant load keeps the layout
        // typed for a backend.
        let slot = self.builder.alloca(IrType::struct_ref(&enum_name));
        self.builder.store(value, slot);
        let disc = self
          .builder
          .extract_field(value, &enum_name, 0u32, IrType::I64);
        let done = self.builder.create_block("destroy.enum.done");
        for (variant, index, owning) in cases {
          let variant_ty = format!("{enum_name}__{variant}");
          let index_value = self.builder.const_int(IrType::I64, index as i64);
          let is_this = self.builder.eq(disc, index_value);
          let case = self.builder.create_block(format!("destroy.enum.{variant}"));
          let next = self
            .builder
            .create_block(format!("destroy.enum.{variant}.next"));
          self.builder.cond_br(is_this, case, next);
          self.builder.position_at(case);
          let variant_value = self.builder.load(slot, IrType::struct_ref(&variant_ty));
          for (field_index, field_ty) in owning {
            // A nested struct payload recurses through
            // `emit_register_value_destroy`.
            let field =
              self
                .builder
                .extract_field(variant_value, &variant_ty, field_index, field_ty.clone());
            self.emit_register_value_destroy(field, &field_ty);
          }
          self.builder.br(done);
          self.builder.position_at(next);
        }
        self.builder.br(done);
        self.builder.position_at(done);
      }
      IrType::Struct { name } if name != "text" && name != "binary" => {
        let fields: Vec<(u32, IrType)> = match self.builder.module().struct_def(name) {
          Some(def) => def
            .fields
            .iter()
            .enumerate()
            .filter(|(_, (_, field_ty))| self.type_owns_dynamic_array(field_ty))
            .map(|(index, (_, field_ty))| (index as u32, field_ty.clone()))
            .collect(),
          None => ice!("no struct definition for '{name}' while destroying its fields"),
        };
        for (index, field_ty) in fields {
          let field = self
            .builder
            .extract_field(value, name.as_str(), index, field_ty.clone());
          self.emit_register_value_destroy(field, &field_ty);
        }
      }
      IrType::Array { element, size } if self.type_owns_dynamic_array(element) => {
        for index in 0..*size {
          let index_value = self.builder.const_int(IrType::I64, index as i64);
          let element_value =
            self
              .builder
              .extract_array_element(value, index_value, (**element).clone());
          self.emit_register_value_destroy(element_value, element);
        }
      }
      _ => {}
    }
  }

  /// Free the `text` / `binary` bytes owned by the storage at `addr` whose type
  /// is `ty`, recursively through a struct, optional, or enum value. This is the
  /// reassignment counterpart of `emit_text_data_auto_free`: the scope-exit
  /// pass frees only the value that is live then, so an overwritten value must
  /// be released before the new one is stored (LDP-0003 §3.1.2, T-040).
  ///
  /// Dynamic-array payloads are deliberately not walked here: their destructor
  /// frees each element, and a second walk would double-free the same bytes.
  fn emit_owned_text_destroy(&mut self, addr: ValueId, ty: &IrType) {
    let value = if Self::collects_text_by_value(ty) {
      self.builder.load(addr, ty.clone())
    } else {
      addr
    };
    let mut ptrs = Vec::new();
    self.collect_text_allocas(value, ty, &mut ptrs);
    for ptr in &ptrs {
      self
        .builder
        .call_void_named("__lale_free_pointer", vec![*ptr]);
    }
  }

  /// Free the `text` / `binary` bytes owned by an in-register value, the
  /// counterpart of `emit_owned_text_destroy` for a value that has already been
  /// loaded (LDP-0003 §3.1.2, T-040).
  fn emit_register_text_destroy(&mut self, value: ValueId, ty: &IrType) {
    if !Self::collects_text_by_value(ty) {
      return;
    }
    let mut ptrs = Vec::new();
    self.collect_text_allocas(value, ty, &mut ptrs);
    for ptr in &ptrs {
      self
        .builder
        .call_void_named("__lale_free_pointer", vec![*ptr]);
    }
  }

  /// Destroy the payload of an optional dynamic array, when it is present.
  ///
  /// The optional layout is `{is_present, payload}`. An absent value's payload
  /// is never initialised, so the destructor branches on the tag instead of
  /// reading it.
  fn emit_optional_dynamic_array_destroy(&mut self, slot: ValueId, inner: &IrType) {
    let struct_name = self.ensure_optional_struct(inner);
    let present_ptr = self.builder.get_field_ptr(slot, &struct_name, 0);
    let present = self.builder.load(present_ptr, IrType::Bool);
    let destroy_block = self.builder.create_block("destroy.optional_array");
    let exit = self.builder.create_block("destroy.optional_array.exit");
    self.builder.cond_br(present, destroy_block, exit);
    self.builder.position_at(destroy_block);
    let payload_ptr = self.builder.get_field_ptr(slot, &struct_name, 1);
    self.emit_dynamic_array_destroy(payload_ptr, inner.clone());
    self.builder.br(exit);
    self.builder.position_at(exit);
  }

  /// Free string data owned by variables in the current scope (the last scope
  /// on the stack). Called once per test case before leaving the case scope,
  /// and as the first pass of `emit_auto_free` at function exit.
  fn emit_text_data_auto_free(&mut self) {
    // Collect candidates first to avoid borrowing self.scope_stack while mutating self.
    let candidates: Vec<_> = if let Some(scope) = self.scope_stack.last() {
      scope
        .iter()
        .filter(|(name, info)| {
          !self.param_names.contains(*name)
            && !self.consumed_text_allocas.contains(&info.allocation)
            && !self.transferred_text_data.contains(&info.allocation)
            && !self.borrowed_bindings.contains(&info.allocation)
        })
        .map(|(_name, info)| (info.allocation, info.var_type.clone()))
        .collect()
    } else {
      Vec::new()
    };

    // Free string data for text-typed locals (and text fields nested inside
    // composite locals). This must happen before freeing the allocas
    // themselves, because extracting the `.ptr` reads it from the alloca.
    let mut text_ptrs: Vec<ValueId> = Vec::new();
    for (alloca, ty) in &candidates {
      let value = if Self::collects_text_by_value(ty) {
        self.builder.load(*alloca, ty.clone())
      } else {
        *alloca
      };
      self.collect_text_allocas(value, ty, &mut text_ptrs);
    }
    for ptr in &text_ptrs {
      self
        .builder
        .call_void_named("__lale_free_pointer", vec![*ptr]);
    }
  }

  /// Collect every `Alloca` destination in the current function.
  ///
  /// `IrBuilder::alloca` hoists all allocas to the function's entry block, so
  /// walking that block captures every stack slot — named and temporary alike.
  fn collect_function_allocas(&self) -> Vec<ValueId> {
    let mut result = Vec::new();
    if let Some(func_id) = self.builder.get_current_func()
      && let Ok(func) = self.builder.module().try_function(func_id)
      && let Some(entry) = func.block(func.entry_block)
    {
      for inst in &entry.instructions {
        if let Instruction::Alloca { dst, .. } = inst {
          result.push(*dst);
        }
      }
    }
    result
  }

  /// Emit __lale_free calls for all text-typed GLOBAL variables at program exit.
  /// Also recursively frees text fields nested inside struct globals.
  fn emit_global_text_auto_free(&mut self) {
    let mut to_free: Vec<ValueId> = Vec::new();
    // Collect candidates first to avoid borrowing scope_stack while mutating self
    let candidates: Vec<_> = if let Some(global_scope) = self.scope_stack.first() {
      global_scope
        .values()
        .map(|info| (info.allocation, info.global_id, info.var_type.clone()))
        .collect()
    } else {
      Vec::new()
    };
    for (allocation, global_id, ty) in &candidates {
      // Re-derive the global's address at the epilogue instead of reusing the
      // allocation value id: the original `globaladdr` may live inside a
      // mode-guarded block (e.g. an auto-defined `write ... to var` target)
      // that is skipped in the other mode, leaving the value undefined.
      let addr = match global_id {
        Some(gid) => self.builder.global_addr(*gid),
        None => *allocation,
      };
      let value = if Self::collects_text_by_value(ty) {
        self.builder.load(addr, ty.clone())
      } else {
        addr
      };
      self.collect_text_allocas(value, ty, &mut to_free);
    }

    // Suite-level globals are not in the global scope map (the suite scope is
    // popped before the epilogue), so free their text data explicitly here.
    let suite_candidates: Vec<_> = self
      .suite_globals
      .iter()
      .map(|(gid, ty)| (*gid, ty.clone()))
      .collect();
    for (gid, ty) in &suite_candidates {
      let addr = self.builder.global_addr(*gid);
      let value = if Self::collects_text_by_value(ty) {
        self.builder.load(addr, ty.clone())
      } else {
        addr
      };
      self.collect_text_allocas(value, ty, &mut to_free);
    }

    // Globals from merged non-root modules (and the stdlib/builtins) are copied
    // into this module without their own synthetic `main`, whose epilogue would
    // have freed them. The root epilogue is the single program-end cleanup, so
    // include every merged definition not already covered above. An `Import`
    // entry is a placeholder for another module's storage, not a definition.
    let mut covered: std::collections::HashSet<GlobalId> =
      candidates.iter().filter_map(|(_, gid, _)| *gid).collect();
    for (gid, _) in &self.suite_globals {
      covered.insert(*gid);
    }
    let module_globals: Vec<(GlobalId, IrType)> = self
      .builder
      .module()
      .globals
      .iter()
      .filter(|g| g.linkage != Linkage::Import && !covered.contains(&g.id))
      .map(|g| (g.id, g.ty.clone()))
      .collect();
    for (gid, ty) in module_globals {
      let addr = self.builder.global_addr(gid);
      let value = if Self::collects_text_by_value(&ty) {
        self.builder.load(addr, ty.clone())
      } else {
        addr
      };
      self.collect_text_allocas(value, &ty, &mut to_free);
    }

    for ptr in &to_free {
      self
        .builder
        .call_void_named("__lale_free_pointer", vec![*ptr]);
    }
  }

  /// Emit `Destroy` for every dynamic-array GLOBAL at program exit.
  ///
  /// A global descriptor is static storage, so only the payload it owns is
  /// released (LDP-0003 §4.2.4). The address is re-derived through `global_addr`
  /// for the same dominance reason as `emit_global_text_auto_free`: the original
  /// `globaladdr` may sit inside a mode-guarded block that the other mode skips.
  /// Suite-scope globals are not in the global scope map (their scope is popped
  /// before the epilogue), so their tracked ids are walked too.
  fn emit_global_dynamic_array_auto_destroy(&mut self) {
    // Collect first: emitting instructions needs `&mut self`.
    let mut candidates: Vec<(GlobalId, IrType)> = Vec::new();
    if let Some(global_scope) = self.scope_stack.first() {
      for info in global_scope.values() {
        // Locals never live in the global scope, so every entry carries an id.
        if let Some(gid) = info.global_id
          && self.type_owns_dynamic_array(&info.var_type)
        {
          candidates.push((gid, info.var_type.clone()));
        }
      }
    }
    for (gid, ty) in &self.suite_globals {
      if self.type_owns_dynamic_array(ty) {
        candidates.push((*gid, ty.clone()));
      }
    }

    // Globals from merged non-root modules (and the stdlib/builtins) are copied
    // into this module without their own synthetic `main`, whose epilogue would
    // have released them. The root epilogue is the single program-end cleanup,
    // so include every merged definition not already covered above. An `Import`
    // entry is a placeholder for another module's storage, not a definition.
    let mut covered: std::collections::HashSet<GlobalId> =
      candidates.iter().map(|(gid, _)| *gid).collect();
    for (gid, _) in &self.suite_globals {
      covered.insert(*gid);
    }
    let module_globals: Vec<(GlobalId, IrType)> = self
      .builder
      .module()
      .globals
      .iter()
      .filter(|g| g.linkage != Linkage::Import && !covered.contains(&g.id))
      .filter(|g| self.type_owns_dynamic_array(&g.ty))
      .map(|g| (g.id, g.ty.clone()))
      .collect();
    candidates.extend(module_globals);

    for (gid, ty) in candidates {
      let addr = self.builder.global_addr(gid);
      self.emit_owned_value_destroy(addr, &ty);
    }
  }

  /// True when a value of this type owns at least one dynamic-array payload,
  /// directly or through a struct field, optional payload, or fixed-array
  /// element.
  ///
  /// This is the destruction predicate, deliberately narrower than
  /// `type_owns_heap_data`: `text` / `binary` bytes have their own auto-free
  /// pass, and visiting them here would free the same buffer twice.
  fn type_owns_dynamic_array(&self, ty: &IrType) -> bool {
    match ty {
      IrType::DynamicArray { .. } => true,
      // A lexicon owns its entry and index buffers (LDP-0005 §3.7).
      IrType::Lexicon { .. } => true,
      IrType::Optional(inner) => self.type_owns_dynamic_array(inner),
      IrType::Struct { name } if name == "text" || name == "binary" => false,
      // An enum owns an array when any of its variants carries one. The enum's
      // own struct is a word slot, so the variant structs are the only place the
      // field types are visible (T-044).
      IrType::Struct { name } if self.enum_variants.contains_key(name) => self
        .enum_variant_payload_fields(name)
        .iter()
        .any(|(_, _, fields)| {
          fields
            .iter()
            .any(|(_, field_ty)| self.type_owns_dynamic_array(field_ty))
        }),
      IrType::Struct { name } => self.builder.module().struct_def(name).is_some_and(|def| {
        def
          .fields
          .iter()
          .any(|(_, field_ty)| self.type_owns_dynamic_array(field_ty))
      }),
      IrType::Array { element, .. } => self.type_owns_dynamic_array(element),
      _ => false,
    }
  }

  /// Every variant of `enum_name`, as `(variant name, discriminant, payload
  /// fields)`, where a payload field is its **variant field index** and IR type.
  ///
  /// The variant struct carries the discriminant at field 0, so payload fields
  /// start at index 1. The enum's own struct knows nothing about them: it is a
  /// word slot sized for the widest variant (T-044).
  fn enum_variant_payload_fields(&self, enum_name: &str) -> EnumVariantFields {
    let variants = match self.enum_variants.get(enum_name) {
      Some(variants) => variants.clone(),
      None => return Vec::new(),
    };
    variants
      .into_iter()
      .map(|(variant, index)| {
        let variant_ty = format!("{enum_name}__{variant}");
        let fields = match self.builder.module().struct_def(&variant_ty) {
          Some(def) => def
            .fields
            .iter()
            .enumerate()
            .skip(1)
            .map(|(position, (_, field_ty))| (position as u32, field_ty.clone()))
            .collect(),
          None => ice!(
            "enum_variant_payload_fields: missing variant struct '{}'",
            variant_ty
          ),
        };
        (variant, index, fields)
      })
      .collect()
  }

  /// True for a by-value parameter that already arrives owning its array
  /// payload — a bare descriptor or an optional descriptor — so the callee
  /// adopts it instead of copying again (LDP-0003 §3.1.2).
  fn is_owning_array_parameter(ty: &IrType) -> bool {
    match ty {
      IrType::DynamicArray { .. } => true,
      // A by-value lexicon argument also arrives as an owned descriptor: the
      // caller copies an lvalue and moves an rvalue (LDP-0005 §2.1, §3.1).
      IrType::Lexicon { .. } => true,
      IrType::Optional(inner) => matches!(inner.as_ref(), IrType::DynamicArray { .. }),
      _ => false,
    }
  }

  /// Whether a value of this type is loaded (rather than treated as a pointer)
  /// before its nested `str` data is collected for auto-free. Structs and
  /// optionals are in-register values once loaded; arrays stay pointer-like in
  /// the IR.
  fn collects_text_by_value(ty: &IrType) -> bool {
    matches!(ty, IrType::Struct { .. } | IrType::Optional(_))
  }

  /// Maximum number of `text` / `binary` leaves a value of `ty` can own.
  ///
  /// A nested enum contributes the maximum over its own variants, so the slot
  /// budget is known before any branch is generated (T-060).
  fn text_leaf_count(&self, ty: &IrType) -> usize {
    match ty {
      IrType::Struct { name } if matches!(name.as_str(), "text" | "binary") => 1,
      IrType::Struct { name } if self.enum_variants.contains_key(name) => {
        let variants = self.enum_variants.get(name).cloned().unwrap_or_default();
        let mut max_leaves = 0usize;
        for (variant, _) in &variants {
          let variant_ty = format!("{name}__{variant}");
          let count: usize = match self.builder.module().struct_def(&variant_ty) {
            Some(def) => def
              .fields
              .iter()
              .skip(1)
              .map(|(_, field_ty)| self.text_leaf_count(field_ty))
              .sum(),
            None => ice!("text_leaf_count: missing variant struct '{}'", variant_ty),
          };
          max_leaves = max_leaves.max(count);
        }
        max_leaves
      }
      IrType::Struct { name } => match self.builder.module().struct_def(name) {
        Some(def) => def
          .fields
          .iter()
          .map(|(_, field_ty)| self.text_leaf_count(field_ty))
          .sum(),
        None => ice!("text_leaf_count: missing struct definition for '{}'", name),
      },
      IrType::Optional(inner) => self.text_leaf_count(inner),
      IrType::Array { .. } => {
        let element = Self::innermost_array_element(ty);
        let count: i64 = Self::array_dimensions_from_ir_type(ty).iter().product();
        self.text_leaf_count(&element) * count.max(0) as usize
      }
      _ => 0,
    }
  }

  /// Store the `text` / `binary` data pointers reachable from a value of `ty`
  /// into `slots`, starting at `base`. Slots not reached by the active run-time
  /// variant keep their null value.
  fn store_text_leaf_slots(&mut self, value: ValueId, ty: &IrType, base: usize, slots: &[ValueId]) {
    if self.text_leaf_count(ty) == 0 {
      return;
    }
    match ty {
      IrType::Struct { name } if matches!(name.as_str(), "text" | "binary") => {
        let ptr = self
          .builder
          .extract_field(value, name, 0, IrType::raw_ptr());
        self.builder.store(ptr, slots[base]);
      }
      IrType::Struct { name } if self.enum_variants.contains_key(name) => {
        // An enum's active variant is known only at run time, so spill the
        // value into its word slot and dispatch on the discriminant. Each case
        // loads the slot as its variant struct and recurses into its payload
        // fields, which may themselves be enums (T-060).
        let variants = self.enum_variants.get(name).cloned().unwrap_or_default();
        let enum_slot = self.builder.alloca(IrType::struct_ref(name));
        self.builder.store(value, enum_slot);
        let disc = self.builder.extract_field(value, name, 0, IrType::I64);
        let done = self.builder.create_block("enum.text.done");
        for (variant, index) in variants {
          let variant_ty = format!("{name}__{variant}");
          let variant_fields: Vec<(u32, IrType)> =
            match self.builder.module().struct_def(&variant_ty) {
              Some(def) => def
                .fields
                .iter()
                .enumerate()
                .skip(1)
                .filter(|(_, (_, field_ty))| self.text_leaf_count(field_ty) > 0)
                .map(|(position, (_, field_ty))| (position as u32, field_ty.clone()))
                .collect(),
              None => ice!(
                "store_text_leaf_slots: missing variant struct '{}'",
                variant_ty
              ),
            };
          if variant_fields.is_empty() {
            continue;
          }
          let index_value = self.builder.const_int(IrType::I64, index as i64);
          let is_this = self.builder.eq(disc, index_value);
          let case = self.builder.create_block(format!("enum.text.{variant}"));
          let next = self
            .builder
            .create_block(format!("enum.text.{variant}.next"));
          self.builder.cond_br(is_this, case, next);
          self.builder.position_at(case);
          let variant_value = self
            .builder
            .load(enum_slot, IrType::struct_ref(&variant_ty));
          let mut offset = base;
          for (field_index, field_ty) in variant_fields {
            let leaf_count = self.text_leaf_count(&field_ty);
            let field =
              self
                .builder
                .extract_field(variant_value, &variant_ty, field_index, field_ty.clone());
            self.store_text_leaf_slots(field, &field_ty, offset, slots);
            offset += leaf_count;
          }
          self.builder.br(done);
          self.builder.position_at(next);
        }
        self.builder.br(done);
        self.builder.position_at(done);
      }
      IrType::Struct { name } => {
        // Use the IR module's struct definition (not `type_layouts`) because it
        // carries the correct field layout.
        let struct_fields: Vec<(u32, IrType)> = match self.builder.module().struct_def(name) {
          Some(def) => def
            .fields
            .iter()
            .enumerate()
            .filter(|(_, (_, field_ty))| self.text_leaf_count(field_ty) > 0)
            .map(|(index, (_, field_ty))| (index as u32, field_ty.clone()))
            .collect(),
          None => ice!(
            "store_text_leaf_slots: missing struct definition for '{}'",
            name
          ),
        };
        let mut offset = base;
        for (idx, field_ty) in struct_fields {
          let leaf_count = self.text_leaf_count(&field_ty);
          let field_val = self
            .builder
            .extract_field(value, name, idx, field_ty.clone());
          self.store_text_leaf_slots(field_val, &field_ty, offset, slots);
          offset += leaf_count;
        }
      }
      IrType::Optional(inner) => {
        // An optional is in-register here. Its payload is field index 1.
        let struct_name = crate::ir::optional_struct_name(inner);
        let inner_val = self
          .builder
          .extract_field(value, &struct_name, 1, (**inner).clone());
        self.store_text_leaf_slots(inner_val, inner, base, slots);
      }
      IrType::Array { .. } => {
        // A fixed array's value is **flat** in row-major order (LDP-0003
        // §3.2.1), so walk the innermost element count and recurse with the
        // innermost element type.
        let element = Self::innermost_array_element(ty);
        let count: i64 = Self::array_dimensions_from_ir_type(ty).iter().product();
        let per_element = self.text_leaf_count(&element);
        for i in 0..count {
          let index = self.builder.const_int(IrType::I64, i);
          let elem_val = self
            .builder
            .extract_array_element(value, index, element.clone());
          self.store_text_leaf_slots(elem_val, &element, base + (i as usize) * per_element, slots);
        }
      }
      _ => {}
    }
  }

  /// Recursively collect the `.ptr` values of text data owned by an aggregate
  /// value (a struct, enum, optional, or array). For a `str`, extracts
  /// the `.ptr` field directly. Structs and optionals are in-register
  /// values; arrays are pointer-like, so their `value` is a pointer.
  fn collect_text_allocas(&mut self, value: ValueId, ty: &IrType, out: &mut Vec<ValueId>) {
    let leaf_count = self.text_leaf_count(ty);
    if leaf_count == 0 {
      return;
    }
    let slots: Vec<ValueId> = (0..leaf_count)
      .map(|_| {
        let slot = self.builder.alloca(IrType::raw_ptr());
        let null = self.builder.const_null();
        self.builder.store(null, slot);
        slot
      })
      .collect();
    self.store_text_leaf_slots(value, ty, 0, &slots);
    for slot in &slots {
      out.push(self.builder.load(*slot, IrType::raw_ptr()));
    }
  }

  /// Clear the pointers a local's value owns, so the frame cleanup that frees
  /// `text` / `binary` data is a no-op on the returning path only
  /// (LDP-0003 §3.1.2).
  ///
  /// The cleanup pass is emitted once for the whole function, not per path, so a
  /// compile-time "this local was returned" marker would also skip the free on a
  /// sibling path that did not return — turning a transferred value into a leak.
  /// Clearing the owner at the return site hands the buffers to the caller and
  /// leaves every other path's free intact. The traversal mirrors
  /// `collect_text_allocas`, which is what the cleanup frees.
  fn emit_ownership_clear(&mut self, slot: ValueId, ty: &IrType) {
    match ty {
      // A cleared `text` / `binary` keeps its shape: the whole value becomes an
      // empty one (null pointer, zero lengths) rather than a bare `null`, so a
      // later load of the enclosing struct still sees a text value.
      IrType::Struct { name } if name == "text" => {
        let empty = self.empty_owned_value(name);
        self.builder.store(empty, slot);
      }
      IrType::Struct { name } if name == "binary" => {
        let empty = self.empty_owned_value(name);
        self.builder.store(empty, slot);
      }
      // A moved-out lexicon leaves an empty descriptor behind so the frame
      // cleanup's Destroy sees nothing to release (LDP-0005 §3.7.3).
      IrType::Lexicon { value, .. } => {
        let empty = self.builder.lexicon_init((**value).clone());
        self.builder.store(empty, slot);
      }
      // A composite that owns buffers is rebuilt in registers with its owned
      // leaves cleared and stored back. A field of a nested struct is one
      // aggregate entry in storage, so an address walk would not reach it.
      IrType::Struct { .. } | IrType::Optional(_) if self.type_owns_heap_data(ty) => {
        let value = self.builder.load(slot, ty.clone());
        let cleared = self.clear_register_value(value, ty);
        self.builder.store(cleared, slot);
      }
      IrType::Array { element, size } => {
        let element_size = self.ir_type_size(element);
        for index in 0..*size {
          let offset = self
            .builder
            .const_int(IrType::I64, (index as i64) * element_size);
          let element_ptr = self.builder.add(slot, offset, IrType::raw_ptr());
          self.emit_ownership_clear(element_ptr, element);
        }
      }
      // A dynamic array clears all of its descriptor words at its own return
      // site; a vector component has no addressable slot here and keeps the
      // compile-time transfer marker.
      _ => {}
    }
  }

  /// Clear a descriptor value to the zero-product shape: a null `ptr`, the
  /// declared rank, and zero extents (LDP-0003 §2.1.8).
  fn build_cleared_descriptor(&mut self, rank: u64, ty: &IrType) -> ValueId {
    let fields = match crate::ir::dynamic_array_descriptor_fields(rank) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank {rank}"),
    };
    let mut words = Vec::with_capacity(fields.len());
    for field in fields {
      match field.name.as_str() {
        "ptr" => words.push(self.builder.const_null()),
        "rank" => {
          let rank_value = self.builder.const_uint(IrType::U64, rank);
          words.push(rank_value);
        }
        _ => {
          let zero = self.builder.const_uint(IrType::U64, 0);
          words.push(zero);
        }
      }
    }
    self.builder.build_dynamic_array_value(ty.clone(), words)
  }

  /// The in-register counterpart of `emit_ownership_clear`: return `value`
  /// rebuilt with every owned leaf cleared, so a consumer can take the buffers
  /// and the destructor sees nothing to release (LDP-0003 §3.1.2).
  fn clear_register_value(&mut self, value: ValueId, ty: &IrType) -> ValueId {
    match ty {
      IrType::Struct { name } if name == "text" || name == "binary" => self.empty_owned_value(name),
      IrType::Lexicon { value, .. } => self.builder.lexicon_init((**value).clone()),
      IrType::DynamicArray { rank, .. } => self.build_cleared_descriptor(*rank, ty),
      IrType::Optional(inner) if matches!(inner.as_ref(), IrType::DynamicArray { .. }) => {
        self.build_optional_none(inner)
      }
      IrType::Struct { name } if self.enum_variants.contains_key(name) => {
        self.clear_enum_value(value, name)
      }
      IrType::Struct { name } => {
        let fields: Vec<(u32, IrType)> = match self.builder.module().struct_def(name) {
          Some(def) => def
            .fields
            .iter()
            .enumerate()
            .map(|(index, (_, field_ty))| (index as u32, field_ty.clone()))
            .collect(),
          None => ice!("no struct definition for '{name}' while clearing its value"),
        };
        let mut cleared = Vec::with_capacity(fields.len());
        for (index, field_ty) in fields {
          let field = self
            .builder
            .extract_field(value, name, index, field_ty.clone());
          cleared.push(if self.type_owns_heap_data(&field_ty) {
            self.clear_register_value(field, &field_ty)
          } else {
            field
          });
        }
        self.builder.build_struct_value(name, cleared)
      }
      IrType::Optional(inner) => {
        // Rebuild the optional around a cleared payload. The cleared payload is
        // built inside the `present` branch, so an absent payload (which is not
        // initialised) is never traversed.
        let struct_name = self.ensure_optional_struct(inner);
        let present = self
          .builder
          .extract_field(value, &struct_name, 0, IrType::Bool);
        let slot = self.builder.alloca(ty.clone());
        let none = self.build_optional_none(inner);
        self.builder.store(none, slot);
        let keep = self.builder.create_block("clear.optional.keep");
        let exit = self.builder.create_block("clear.optional.exit");
        self.builder.cond_br(present, keep, exit);
        self.builder.position_at(keep);
        let payload = self
          .builder
          .extract_field(value, &struct_name, 1, inner.as_ref().clone());
        let cleared_payload = self.clear_register_value(payload, inner);
        let wrapped = self.builder.some(cleared_payload);
        self.builder.store(wrapped, slot);
        self.builder.br(exit);
        self.builder.position_at(exit);
        self.builder.load(slot, ty.clone())
      }
      _ => value,
    }
  }

  /// Return an enum value with the **active variant's** owned fields cleared, so
  /// a returned enum hands its buffers to the caller and this frame's destructor
  /// sees nothing to release (T-044).
  ///
  /// The enum's own struct is a word slot, so the owned fields are visible only
  /// through the variant layout: the value is spilled, the active variant is
  /// rebuilt with its owned leaves cleared, and the result is loaded back. The
  /// cleared variant is written back into the enum-sized slot, so the caller
  /// reads the same image a normal assignment would produce.
  fn clear_enum_value(&mut self, value: ValueId, enum_name: &str) -> ValueId {
    let enum_type = IrType::struct_ref(enum_name);
    let cases: EnumVariantFields = self
      .enum_variant_payload_fields(enum_name)
      .into_iter()
      .map(|(variant, index, fields)| {
        let owning: Vec<(u32, IrType)> = fields
          .into_iter()
          .filter(|(_, field_ty)| self.type_owns_heap_data(field_ty))
          .collect();
        (variant, index, owning)
      })
      .filter(|(_, _, owning)| !owning.is_empty())
      .collect();
    if cases.is_empty() {
      return value;
    }

    let slot = self.builder.alloca(enum_type.clone());
    self.builder.store(value, slot);
    let disc = self
      .builder
      .extract_field(value, enum_name, 0u32, IrType::I64);
    let done = self.builder.create_block("clear.enum.done");
    for (variant, index, owning) in cases {
      let variant_ty = format!("{enum_name}__{variant}");
      let index_value = self.builder.const_int(IrType::I64, index as i64);
      let is_this = self.builder.eq(disc, index_value);
      let case = self.builder.create_block(format!("clear.enum.{variant}"));
      let next = self
        .builder
        .create_block(format!("clear.enum.{variant}.next"));
      self.builder.cond_br(is_this, case, next);
      self.builder.position_at(case);

      let all_fields: Vec<(u32, IrType)> = match self.builder.module().struct_def(&variant_ty) {
        Some(def) => def
          .fields
          .iter()
          .enumerate()
          .map(|(position, (_, field_ty))| (position as u32, field_ty.clone()))
          .collect(),
        None => ice!("no struct definition for '{variant_ty}' while clearing an enum"),
      };
      let variant_value = self.builder.load(slot, IrType::struct_ref(&variant_ty));
      let mut rebuilt = Vec::with_capacity(all_fields.len());
      for (field_index, field_ty) in all_fields {
        let field =
          self
            .builder
            .extract_field(variant_value, &variant_ty, field_index, field_ty.clone());
        rebuilt.push(if owning.iter().any(|(owned, _)| *owned == field_index) {
          self.clear_register_value(field, &field_ty)
        } else {
          field
        });
      }
      let cleared = self.builder.build_struct_value(&variant_ty, rebuilt);
      self.builder.store(cleared, slot);
      self.builder.br(done);
      self.builder.position_at(next);
    }
    self.builder.br(done);
    self.builder.position_at(done);
    self.builder.load(slot, enum_type)
  }

  /// The empty value of an owning buffer type: a null pointer and zero lengths.
  /// Used to give away the buffers a moved-from local used to own.
  fn empty_owned_value(&mut self, name: &str) -> ValueId {
    let pointer = self.builder.const_int(IrType::raw_ptr(), 0);
    let zero = self.builder.const_uint(IrType::U64, 0);
    match name {
      "text" => self.builder.build_text_value(pointer, zero, zero),
      "binary" => self
        .builder
        .build_struct_value("binary", vec![pointer, zero]),
      other => ice!("empty_owned_value: '{other}' owns no buffer"),
    }
  }

  /// Emit all collected `on exit` statements.
  /// Called at every function exit point (explicit returns and end-of-function).
  fn emit_on_exit_stmts(&mut self) -> CompileResult<()> {
    let stmts: Vec<Stmt> = self.on_exit_stmts.clone();
    for stmt in stmts {
      self.try_generate_stmt(&stmt)?;
    }
    Ok(())
  }

  /// Panic-wrapper for callers that can't propagate CompileResult.
  /// Used by `generate_*` methods that delegate to `try_generate_*`.
  fn unwrap_or_panic<T>(result: CompileResult<T>, context: &str) -> T {
    result.unwrap_or_else(|e| ice!("IR generation error in {}: {}", context, e))
  }

  /// Look up a variable in the scope stack, searching from innermost to outermost scope.
  fn lookup_var(&self, name: &str) -> Option<VarInfo> {
    for scope in self.scope_stack.iter().rev() {
      if let Some(var_info) = scope.get(name) {
        return Some(var_info.clone());
      }
    }
    None
  }

  /// Resolve an imported global variable by name. Returns `(global_id, ir_type)`
  /// when `name` is an imported/exported cross-module symbol. Uses the SQLite
  /// symbol manager as the source of truth.
  ///
  /// When the global is not yet in the current module (a standalone user-module
  /// pass referencing a global that lives in another module's IR), a placeholder
  /// global is created. `copy_module_to_target` then remaps the placeholder to the
  /// real global by name during the merge.
  fn lookup_imported_global(&mut self, name: &str) -> Option<(GlobalId, IrType)> {
    let manager = self.symbol_manager?;
    let symbol = match manager.lookup_var_symbol(name) {
      Ok(Some(s)) => s,
      // Not a variable, or the SQLite lookup failed — either way this is not an
      // imported global, so the caller falls back to its normal error path.
      _ => return None,
    };
    if !matches!(
      symbol.linkage,
      crate::ast::definitions::Linkage::Import | crate::ast::definitions::Linkage::Export
    ) {
      return None;
    }
    let ir_ty = self.type_string_to_ir_type(&symbol.data_type);
    // Qualify by the source module (prefer the Import entry, which records where
    // the name was imported from); stdlib/root globals are unqualified, so fall
    // back to the bare name when the qualified form doesn't exist.
    let source = match manager.imported_var_source(name) {
      Ok(Some(src)) => src,
      _ => symbol.module_path.clone(),
    };
    let qualified = if source.is_empty() {
      name.to_string()
    } else {
      format!("{}.{}", source, name)
    };
    let existing = self
      .builder
      .module()
      .globals
      .iter()
      .find(|g| g.name == qualified)
      .map(|g| g.id);
    let existing = existing.or_else(|| {
      self
        .builder
        .module()
        .globals
        .iter()
        .find(|g| g.name == name)
        .map(|g| g.id)
    });
    let gid = match existing {
      Some(id) => id,
      None => self
        .builder
        .add_global(qualified, ir_ty.clone(), Linkage::Import),
    };
    Some((gid, ir_ty))
  }

  /// Resolve module-qualified member access (`math.e`). Returns the exported
  /// global's `(id, type)` when `object` names a single-segment module and
  /// `member` is one of its exported value symbols, or `None` otherwise.
  fn module_member_global(&mut self, object: &Expr, member: &str) -> Option<(GlobalId, IrType)> {
    let Expr::Identifier(id) = object else {
      return None;
    };
    self.module_member_global_by_name(id.name(), member)
  }

  /// Resolve a module-qualified symbol by module name and member name.
  fn module_member_global_by_name(
    &mut self,
    module_name: &str,
    member: &str,
  ) -> Option<(GlobalId, IrType)> {
    let manager = self.symbol_manager?;
    // Not a type or variable — a module name.
    if manager.lookup_type(module_name).is_some() {
      return None;
    }
    let is_variable = matches!(manager.lookup_var_symbol(module_name), Ok(Some(_)));
    if is_variable {
      return None;
    }
    let module_filename = format!("{}.lale", module_name);
    let exports = match manager.get_exports(&module_filename) {
      Ok(e) => e,
      Err(e) => ice!("get_exports failed for '{}': {e}", module_filename),
    };
    let symbol = exports.get(member)?;
    let ir_ty = self.type_string_to_ir_type(&symbol.data_type);
    // The IR global is qualified by module, matching `try_generate_var_def`.
    let qualified = format!("{}.{}", module_filename, member);
    let existing = self
      .builder
      .module()
      .globals
      .iter()
      .find(|g| g.name == qualified)
      .map(|g| g.id);
    let gid = match existing {
      Some(id) => id,
      None => self
        .builder
        .add_global(&qualified, ir_ty.clone(), Linkage::Import),
    };
    Some((gid, ir_ty))
  }

  /// Look up the constant value of an *effectively constant* variable (never
  /// reassigned, never shared), if the symbol manager is available.
  fn lookup_effectively_constant(&self, name: &str) -> Option<ConstValue> {
    self
      .symbol_manager
      .and_then(|sm| sm.lookup_effectively_constant_value(name))
  }

  /// Emit an IR constant for `cv`, coerced to the variable's declared `ty`.
  /// Returns `None` for values/type combinations that cannot be folded (e.g.
  /// aggregates or strings), so the caller falls back to the normal load path.
  fn emit_const_value(&mut self, ty: &IrType, cv: &ConstValue) -> Option<ValueId> {
    match ty {
      IrType::Bool => match cv {
        ConstValue::Bool(b) => Some(self.builder.const_bool(*b)),
        _ => None,
      },
      IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64 => cv
        .as_signed()
        .map(|v| self.builder.const_int(ty.clone(), v)),
      IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 => cv
        .as_unsigned()
        .map(|v| self.builder.const_uint(ty.clone(), v)),
      IrType::F16 | IrType::F32 | IrType::F64 => {
        cv.to_f64().map(|v| self.builder.const_float(ty.clone(), v))
      }
      _ => None,
    }
  }

  /// Convert a folded `ConstValue` to an IR `Constant` for a global of the given
  /// declared type. The signed/unsigned distinction is taken from `ty`, so an
  /// integer literal `5` becomes `Constant::Uint(5)` for a `u32` global.
  fn const_value_to_constant(cv: &ConstValue, ty: &IrType) -> Option<crate::ir::module::Constant> {
    use crate::ir::module::Constant;
    // A present optional wraps the payload; the declared inner type decides the
    // payload's spelling.
    if let IrType::Optional(inner) = ty {
      return Self::const_value_to_constant(cv, inner)
        .map(|value| Constant::Optional(Some(Box::new(value))));
    }
    let is_unsigned = matches!(ty, IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64);
    match cv {
      ConstValue::Bool(b) => Some(Constant::Bool(*b)),
      ConstValue::Int(i) => {
        if is_unsigned {
          Some(Constant::Uint(*i as u64))
        } else {
          Some(Constant::Int(*i))
        }
      }
      ConstValue::Uint(u) => Some(Constant::Uint(*u)),
      ConstValue::Float(bits) => Some(Constant::Float(f64::from_bits(*bits))),
      ConstValue::Text(s) => match ty {
        // A bare string constant materialises only for a `text` / `binary`
        // global. An optional text (or another wrapper) has no single-slot
        // constant spelling and keeps the runtime store path.
        IrType::Struct { name } if matches!(name.as_str(), "text" | "binary") => {
          Some(Constant::String(s.clone()))
        }
        _ => None,
      },
      ConstValue::Binary(bytes) => match ty {
        IrType::Struct { name } if name == "binary" => Some(Constant::Binary(bytes.clone())),
        IrType::Byte if bytes.len() == 1 => Some(Constant::Uint(bytes[0] as u64)),
        _ => None,
      },
    }
  }

  /// Evaluate an expression to a compile-time constant using only literals and
  /// *effectively constant* module-globals (never reassigned, never shared).
  ///
  /// This is the IR-generation counterpart to the analyzer's
  /// `expr_const_value_typed`. It folds arithmetic, comparison, logical,
  /// shift, bitwise, power, text-concatenation, and built-in `abs` operations
  /// with `const_eval`, keyed off the declared numeric type. Unlike the
  /// analyzer, IR generation has no flow-sensitive information, so an
  /// identifier only folds when it is *effectively constant* (a true
  /// program-wide constant) and a module-global — mirroring the constraints of
  /// [`Self::emit_const_value`].
  ///
  /// The result is three-valued: `Value` (folded), `Unknown` (an operand is not
  /// a known constant, or the operation is not foldable), or `Trap` (the
  /// operation would trap at runtime).
  fn eval_const(&self, expr: &Expr) -> EvalResult {
    self.eval_const_typed(expr, None)
  }

  /// [`Self::eval_const`] with the expression's declared type available.
  ///
  /// `ty_hint` is what lets `var x as i32 = 5 + 5` fold: neither operand is
  /// typed on its own, so without the declaration the operand type is unknown
  /// and the arithmetic cannot be folded. The hint is the *whole expression's*
  /// declared type, so it is consulted only when that type is numeric — a
  /// comparison's declared type is `bool` and must be ignored. An optional
  /// declaration (`T?`) uses `T`: a present optional's payload has that type.
  fn eval_const_typed(&self, expr: &Expr, ty_hint: Option<&IrType>) -> EvalResult {
    match expr {
      Expr::BoolLiteral(l) => EvalResult::Value(ConstValue::Bool(l.value)),
      Expr::StringLiteral(l) => {
        // Only a literal with no embedded values is a compile-time constant:
        // `{expr}` depends on runtime state.
        let mut text = String::new();
        for part in &l.parts {
          match part {
            StringPart::Text(chunk) => text.push_str(&chunk.node),
            StringPart::EmbeddedValue(_) => return EvalResult::Unknown,
          }
        }
        EvalResult::Value(ConstValue::Text(text))
      }
      Expr::IntLiteral(l) => EvalResult::Value(ConstValue::Int(l.value)),
      Expr::UintLiteral(u) => EvalResult::Value(ConstValue::Uint(u.value)),
      Expr::FloatLiteral(f) => EvalResult::Value(ConstValue::float(f.value)),
      Expr::HexLiteral(h) => {
        let trimmed = h.value.trim_start_matches("0x").trim_start_matches("0X");
        match i64::from_str_radix(trimmed, 16) {
          Ok(v) => EvalResult::Value(ConstValue::Int(v)),
          Err(_) => EvalResult::Unknown,
        }
      }
      Expr::BinaryLiteral(lit) => EvalResult::Value(ConstValue::Binary(lit.bytes.clone())),
      Expr::Identifier(id) => {
        // Mirror `emit_const_value`: only fold effectively-constant
        // module-globals; function-locals and suite-scoped variables are
        // skipped (the symbol manager's scope resolution diverges from the IR
        // generator's).
        if self.suite_scope_name.is_some() {
          return EvalResult::Unknown;
        }
        let var_name = id.path.join(".");
        let Some(var_info) = self.lookup_var(&var_name) else {
          return EvalResult::Unknown;
        };
        if var_info.global_id.is_none() {
          return EvalResult::Unknown;
        }
        match self.lookup_effectively_constant(&var_name) {
          Some(cv) => EvalResult::Value(cv),
          None => EvalResult::Unknown,
        }
      }
      Expr::Grouped(inner) => self.eval_const_typed(inner, ty_hint),
      Expr::Conversion(conv) => self.eval_const_typed(&conv.operand, ty_hint),
      Expr::Unary(un) => match un.operator {
        UnaryOp::Not => match self.eval_const(&un.operand) {
          EvalResult::Value(ConstValue::Bool(b)) => EvalResult::Value(ConstValue::Bool(!b)),
          other => other,
        },
        UnaryOp::Neg => {
          let info =
            match Self::numeric_type_hint(ty_hint).or_else(|| self.numeric_type_of(&un.operand)) {
              Some(info) => info,
              None => return EvalResult::Unknown,
            };
          match self.eval_const_typed(&un.operand, ty_hint) {
            EvalResult::Value(v) => fold_neg(&info, self.checked_overflow, &v),
            other => other,
          }
        }
        UnaryOp::Invert => {
          let info =
            match Self::numeric_type_hint(ty_hint).or_else(|| self.numeric_type_of(&un.operand)) {
              Some(info) => info,
              None => return EvalResult::Unknown,
            };
          match self.eval_const_typed(&un.operand, ty_hint) {
            EvalResult::Value(v) => fold_bit_not(&info, &v),
            other => other,
          }
        }
        UnaryOp::SizeOf => match self.size_of_constant(&un.operand) {
          Some(bytes) => EvalResult::Value(ConstValue::Uint(bytes)),
          None => EvalResult::Unknown,
        },
        UnaryOp::ValueOf => {
          // `value of o` reads the payload out of a stored optional. Only an
          // effectively constant global has a payload known at compile time; an
          // absent optional aborts at runtime, which is not a value.
          let mut operand = &*un.operand;
          while let Expr::Grouped(inner) = operand {
            operand = inner;
          }
          let Expr::Identifier(id) = operand else {
            return EvalResult::Unknown;
          };
          if self.suite_scope_name.is_some() || id.is_qualified() {
            return EvalResult::Unknown;
          }
          let name = id.name();
          let Some(stack_entry) = self.lookup_var(name) else {
            return EvalResult::Unknown;
          };
          if stack_entry.global_id.is_none() {
            return EvalResult::Unknown;
          }
          match self.lookup_effectively_constant(name) {
            Some(value) => EvalResult::Value(value),
            None => EvalResult::Unknown,
          }
        }
        _ => EvalResult::Unknown,
      },
      Expr::Binary(bin) => {
        // Logical operators fold on booleans and are evaluated eagerly (both
        // operands always evaluated — the interpreter has no short-circuit).
        if matches!(bin.operator, BinaryOp::And | BinaryOp::Or | BinaryOp::Xor) {
          let l = match self.eval_const(&bin.left) {
            EvalResult::Value(ConstValue::Bool(b)) => b,
            other => return other,
          };
          let r = match self.eval_const(&bin.right) {
            EvalResult::Value(ConstValue::Bool(b)) => b,
            other => return other,
          };
          let b = match bin.operator {
            BinaryOp::And => l && r,
            BinaryOp::Or => l || r,
            BinaryOp::Xor => l ^ r,
            _ => unreachable!(),
          };
          return EvalResult::Value(ConstValue::Bool(b));
        }

        // Text concatenation folds when both sides are text constants.
        if matches!(bin.operator, BinaryOp::Append) {
          let l = match self.eval_const_typed(&bin.left, ty_hint) {
            EvalResult::Value(v) => v,
            other => return other,
          };
          let r = match self.eval_const_typed(&bin.right, ty_hint) {
            EvalResult::Value(v) => v,
            other => return other,
          };
          return fold_concat(&l, &r);
        }

        let fold = match operator_fold(bin.operator) {
          Some(fold) => fold,
          None => return EvalResult::Unknown,
        };

        // The fold key is the *operand* type: for arithmetic it equals the
        // result type, for a comparison it is the numeric operand type (the
        // expression's own result type would be `bool`), and a bare literal has
        // no type of its own — the declaration supplies it.
        let info = match Self::numeric_type_hint(ty_hint) {
          Some(info) => info,
          None => {
            let operand_type = self.lookup_expr_type(&bin.left);
            let operand_type = if operand_type == "unknown" {
              self.lookup_expr_type(&bin.right)
            } else {
              operand_type
            };
            match TypeValidator::get_type_category(&operand_type) {
              TypeCategory::Numeric(info) => info,
              _ => return EvalResult::Unknown,
            }
          }
        };

        let l = match self.eval_const_typed(&bin.left, ty_hint) {
          EvalResult::Value(v) => v,
          other => return other,
        };
        let r = match self.eval_const_typed(&bin.right, ty_hint) {
          EvalResult::Value(v) => v,
          other => return other,
        };

        fold_binary_op(fold, &info, self.checked_overflow, &l, &r)
      }
      // A read out of a folded aggregate constant is itself constant: an element
      // of a constant array, or a field of a constant struct value (LDP-0003
      // §2.1.6). Only a scalar result has a `ConstValue` spelling; an aggregate
      // result folds through `element_constant` instead.
      Expr::ArrayIndex(_) | Expr::MemberAccess(_) => {
        match self
          .constant_aggregate(expr)
          .as_ref()
          .and_then(Self::constant_scalar)
        {
          Some(value) => EvalResult::Value(value),
          None => EvalResult::Unknown,
        }
      }
      // The built-in `abs` keeps its argument's type; a constant argument folds
      // to the value the runtime `Abs` instruction would compute (a signed
      // minimum traps).
      Expr::FnCallExpr(call) => {
        if !call.target.node.last().is_some_and(|name| name == "abs")
          || !self.is_builtin_abs()
          || call.arguments.len() != 1
        {
          return EvalResult::Unknown;
        }
        let argument = &call.arguments[0];
        let info = match Self::numeric_type_hint(ty_hint).or_else(|| self.numeric_type_of(argument))
        {
          Some(info) => info,
          None => return EvalResult::Unknown,
        };
        match self.eval_const_typed(argument, ty_hint) {
          EvalResult::Value(value) => fold_abs(&info, &value),
          other => other,
        }
      }
      _ => EvalResult::Unknown,
    }
  }

  /// The scalar value of a folded `Constant`, if it has one.
  fn constant_scalar(constant: &Constant) -> Option<ConstValue> {
    match constant {
      Constant::Int(value) => Some(ConstValue::Int(*value)),
      Constant::Uint(value) => Some(ConstValue::Uint(*value)),
      Constant::Float(value) => Some(ConstValue::float(*value)),
      Constant::Bool(value) => Some(ConstValue::Bool(*value)),
      Constant::String(value) => Some(ConstValue::Text(value.clone())),
      _ => None,
    }
  }

  /// The static value of a constant place expression: an identifier bound to a
  /// folded module-global, or an index/field read out of one (LDP-0003 §2.1.6).
  ///
  /// Only a global that *has* a folded initialiser qualifies — a global built at
  /// module load has no value known at compile time. Indices are 1-based, as in
  /// the language; a read past the folded extent returns `None`.
  fn constant_aggregate(&self, expr: &Expr) -> Option<Constant> {
    let _phase = crate::compiler_oom::PhaseGuard::enter("reading a folded constant");
    let mut expr = expr;
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    match expr {
      Expr::Identifier(id) => {
        // A suite-scoped variable shadows the module global and is invisible to
        // the symbol manager's global lookup.
        if self.suite_scope_name.is_some() {
          return None;
        }
        let name = id.path.join(".");
        // Only a binding that is never written or aliased has its declared
        // initialiser as its value at every use (LDP-0003 §2.1.6).
        if !self
          .symbol_manager
          .is_some_and(|manager| manager.is_effectively_constant_binding(&name))
        {
          return None;
        }
        let stack_entry = self.lookup_var(&name)?;
        let global = self.builder.module().global(stack_entry.global_id?)?;
        global.initializer.clone()
      }
      Expr::ArrayIndex(index) => {
        let mut current = self.constant_aggregate(&index.array)?;
        for subscript in &index.indices {
          let position = match self.eval_const_typed(subscript, Some(&IrType::U64)) {
            EvalResult::Value(ConstValue::Uint(value)) => value,
            EvalResult::Value(ConstValue::Int(value)) if value > 0 => value as u64,
            _ => return None,
          };
          // The language indexes from 1; the constant's vector from 0.
          let offset = position.checked_sub(1)?;
          let index = match usize::try_from(offset) {
            Ok(index) => index,
            // An offset this large cannot index a folded payload.
            Err(_) => return None,
          };
          current = match current {
            Constant::Array(elements) => elements.get(index)?.clone(),
            _ => return None,
          };
        }
        Some(current)
      }
      Expr::MemberAccess(access) => {
        // `xs.elements` and friends are array properties, not struct fields; the
        // descriptor constant would answer with the wrong word.
        if TypeInference::dynamic_array_rank(&self.lookup_expr_type(&access.object)).is_some() {
          return None;
        }
        let current = self.constant_aggregate(&access.object)?;
        match current {
          Constant::Struct(fields) | Constant::Variant { fields, .. } => fields
            .into_iter()
            .find(|(field, _)| field == &access.member.node)
            .map(|(_, value)| value),
          _ => None,
        }
      }
      _ => None,
    }
  }

  /// The element count of a folded array constant of the given rank.
  ///
  /// A zero extent anywhere makes the count zero: the folder keeps the literal's
  /// nesting, so an empty level is an empty `Constant::Array` (or inner arrays of
  /// empty rows) and the product stops there (LDP-0003 §2.1.3, Z4.04).
  fn constant_element_count(constant: &Constant, rank: u64) -> Option<u64> {
    let Constant::Array(elements) = constant else {
      return None;
    };
    let extent = elements.len() as u64;
    if rank <= 1 {
      return Some(extent);
    }
    let inner = match elements.first() {
      Some(first) => Self::constant_element_count(first, rank - 1)?,
      // No rows: the leading extent is zero, so the whole count is zero.
      None => 0,
    };
    extent.checked_mul(inner)
  }

  /// The compile-time content size of `size of <operand>` (LDP-0003 §4.2.14).
  ///
  /// This mirrors [`Self::generate_size_of`] rule for rule: a pure text literal
  /// has its byte length, a constant `text`/`binary` value has the length of its
  /// static bytes, a constant array has `count × element size`, and any other
  /// scalar uses its declared storage size. A content length that is a runtime
  /// fact — an un-folded array, a string with embedded values — has no constant.
  ///
  /// A struct or enum operand is excluded: the runtime helper falls back to an
  /// 8-byte default for them, so folding would bake a placeholder rather than a
  /// size.
  fn size_of_constant(&self, operand: &Expr) -> Option<u64> {
    if let Some(bytes) = Self::text_literal_byte_len(operand) {
      return Some(bytes);
    }

    let type_str = self.lookup_expr_type(operand);
    // A reference is read through: `size of r` measures the target's content.
    let content_type = match TypeInference::strip_reference_prefix(&type_str) {
      Some((_readonly, inner)) => inner.to_string(),
      None => type_str,
    };

    if content_type == "text" || content_type == "binary" {
      return match self.constant_aggregate(operand)? {
        Constant::String(bytes) => Some(bytes.len() as u64),
        Constant::Binary(bytes) => Some(bytes.len() as u64),
        _ => None,
      };
    }

    if is_array_type_str(&content_type) {
      let rank = TypeInference::dynamic_array_rank(&content_type)?;
      let element = TypeInference::dynamic_array_element_type(&content_type)?;
      let count = Self::constant_element_count(&self.constant_aggregate(operand)?, rank)?;
      let element_size = self.ir_type_size(&self.type_string_to_ir_type(element));
      if element_size <= 0 {
        return None;
      }
      return count.checked_mul(element_size as u64);
    }

    // Any other typed operand keeps its declared storage size, from the same
    // ABI layout the storage uses: a scalar, struct, enum, or optional, and a
    // pointer too. An operand with no type of its own has no size to compute,
    // and semantic analysis rejects it before it gets here.
    if content_type == "unknown" {
      return None;
    }
    let operand_ir_type = self.type_string_to_ir_type(&content_type);
    self.builder.module().type_size(&operand_ir_type)
  }

  /// The numeric descriptor of a declared type, for typed folding.
  ///
  /// `None` when the declaration is absent, non-numeric (`bool`, `text`, an
  /// aggregate), or a comparison's `bool` result type — in those cases the
  /// operand's own type has to supply the fold key.
  fn numeric_type_hint(
    ty_hint: Option<&IrType>,
  ) -> Option<crate::semantic_analysis::NumericTypeInfo> {
    let ty = ty_hint?;
    let ty = match ty {
      // A present optional's payload has the inner type, and a folded
      // initialiser is always "present".
      IrType::Optional(inner) => inner.as_ref(),
      other => other,
    };
    match TypeValidator::get_type_category(&ty.to_string()) {
      TypeCategory::Numeric(info) => Some(info),
      _ => None,
    }
  }

  /// Resolve the numeric type descriptor of an expression's operand, for typed
  /// folding. Falls back to the right operand when the left is an untyped
  /// literal (mirroring `lookup_expr_type`'s literal-left handling).
  fn numeric_type_of(&self, expr: &Expr) -> Option<crate::semantic_analysis::NumericTypeInfo> {
    let ty = self.lookup_expr_type(expr);
    match TypeValidator::get_type_category(&ty) {
      TypeCategory::Numeric(info) => Some(info),
      _ => None,
    }
  }

  /// Fold a conditional statement's guard (expression + negation flag) to a
  /// compile-time boolean, or `None` if it cannot be proven.
  ///
  /// `Unknown` and `Trap` both yield `None` (emit both branches); only a folded
  /// boolean constant enables dead-branch elimination.
  fn fold_condition(&self, expr: &Expr, negated: bool) -> Option<bool> {
    match self.eval_const(expr) {
      EvalResult::Value(ConstValue::Bool(b)) => Some(if negated { !b } else { b }),
      _ => None,
    }
  }

  /// Resolve a function name to its suite-qualified form when a suite function
  /// with that name exists in the enclosing test suite. Mirrors the analyzer's
  /// `resolve_fn_name` so IR function calls match the mangled function the
  /// analyzer registered.
  fn resolve_suite_fn_name(&self, name: &str) -> String {
    if let Some(prefix) = &self.suite_scope_name {
      let qualified = format!("{}{}", prefix, name);
      if let Some(manager) = self.symbol_manager
        && manager.function_name_exists(&qualified)
      {
        return qualified;
      }
    }
    name.to_string()
  }

  /// Whether `abs` resolves to the compiler built-in (no user-defined or
  /// imported function named `abs` shadows it).
  fn is_builtin_abs(&self) -> bool {
    let resolved = self.resolve_suite_fn_name("abs");
    !self
      .symbol_manager
      .is_some_and(|sm| sm.function_name_exists(&resolved))
  }

  /// The rendered Lale function type string of a resolved function record (T-023).
  fn function_record_type_string(record: &crate::semantic_analysis::FunctionRecord) -> String {
    let parameters = record
      .parameters
      .iter()
      .map(|param| {
        let ty = crate::semantic_analysis::type_compatibility::TypeInference::type_name_to_string(
          &param.type_annotation,
        );
        match &param.unit {
          Some(unit) => format!("{ty} in {}", unit.raw),
          None => ty,
        }
      })
      .collect::<Vec<_>>()
      .join(", ");
    let ret = match &record.return_unit {
      Some(unit) => format!("{} in {}", record.return_type, unit.raw),
      None => record.return_type.clone(),
    };
    format!("fn ({parameters}) returns {ret}")
  }

  /// The IR callee name for a resolved function record: plain for imported C
  /// symbols and C-ABI exports (except `__lale_` stdlib stubs), full-signature
  /// mangled otherwise.
  fn call_target_name(fn_name: &str, record: &crate::semantic_analysis::FunctionRecord) -> String {
    let linkage = record.linkage.to_lowercase();
    if (linkage == "import" || linkage == "export_c") && !fn_name.starts_with("__lale_") {
      fn_name.to_string()
    } else {
      record.qualified_name.clone()
    }
  }

  /// Enter a control-flow construct: open a sibling-defined set for its branches.
  fn enter_construct(&mut self) {
    self.sibling_defined.push(std::collections::HashSet::new());
  }

  /// Exit a control-flow construct: drop its sibling-defined set.
  fn exit_construct(&mut self) {
    self.sibling_defined.pop();
  }

  /// True if `name` was defined in a previously-generated sibling branch of the
  /// current construct (so its storage should be reused, not reallocated).
  fn is_sibling_join(&self, name: &str) -> bool {
    self
      .sibling_defined
      .last()
      .is_some_and(|s| s.contains(name))
  }

  /// Get the pointer to a variable's storage.
  /// For global variables, emits a GlobalAddr instruction (valid in any function).
  /// For local variables, returns the stored stack-alloca ValueId directly.
  fn var_ptr(&mut self, var_info: &VarInfo) -> ValueId {
    if let Some(global_id) = var_info.global_id {
      self.builder.global_addr(global_id)
    } else {
      var_info.allocation
    }
  }

  /// Load the live element count of a dynamic array from its descriptor.
  ///
  /// Returns `(count, element size in bytes)` when `expr` denotes dynamic-array
  /// storage, so the compile-time `size of` paths stay untouched for fixed arrays.
  /// The count is the product of the per-dimension `count_i` words, so a
  /// rectangular array with a zero extent reports 0 and a rank-1 array keeps its
  /// single `count` word (LDP-0003 §4.2.4). `None` means the expression is not
  /// an array.
  fn try_load_dynamic_array_count(&mut self, expr: &Expr) -> CompileResult<Option<(ValueId, u64)>> {
    let Some((_, storage_type)) = self.dynamic_array_storage(expr)? else {
      return Ok(None);
    };
    let IrType::DynamicArray { element, .. } = &storage_type else {
      return Ok(None);
    };
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!(
        "dynamic-array storage has non-positive element size {element_size} for type '{element}'"
      );
    }
    let Some((count_words, _rank)) = self.dynamic_array_count_words(expr)? else {
      return Ok(None);
    };
    if count_words.is_empty() {
      return Ok(None);
    }
    // A zero extent makes the count zero without multiplying the extents before
    // it, so a rectangular array of shape `n by n by 0` reports 0 even when the
    // product of the earlier extents would overflow (LDP-0003 §2.1.3, Z4.04).
    let count = self.emit_product_reported(&count_words, String::new(), 0, 0);
    Ok(Some((count, element_size as u64)))
  }

  /// The descriptor address and declared type of a dynamic-array value.
  ///
  /// Storage is a variable, a global, an imported global, a **partial** index
  /// of a jagged array whose stored element is itself an array (`rows[1]`,
  /// LDP-0003 §2.1.7), a `.dimensions` result, or an rvalue array that is
  /// materialised into a frame slot (and registered as a statement temporary).
  /// `None` for any other expression. Resolving a partial index can fail (an
  /// index chain that does not land on an array layer), so the failure is
  /// propagated rather than folded into "not storage".
  fn dynamic_array_storage(&mut self, expr: &Expr) -> CompileResult<Option<(ValueId, IrType)>> {
    if let Some(storage) = self.dynamic_array_name_storage(expr) {
      return Ok(Some(storage));
    }
    // A partial index reaches an inner descriptor stored in the outer payload.
    self.dynamic_array_operand_storage(expr)
  }

  /// The descriptor address and declared type of a named dynamic-array variable,
  /// global, or imported global. `None` for any other expression.
  fn dynamic_array_name_storage(&mut self, expr: &Expr) -> Option<(ValueId, IrType)> {
    let name = match expr {
      Expr::Identifier(id) => id.name(),
      Expr::Grouped(inner) => return self.dynamic_array_name_storage(inner),
      _ => return None,
    };
    if let Some(var_info) = self.lookup_var(name) {
      let ptr = self.var_ptr(&var_info);
      // A reference variable stores the 8-byte pointer to a descriptor copy; the
      // array it reads as is the reference's target (LDP-0003 §3.1.4).
      if let IrType::Reference { target } = &var_info.var_type
        && matches!(target.as_ref(), IrType::DynamicArray { .. })
      {
        let reference = self.builder.load(ptr, var_info.var_type.clone());
        return Some((reference, target.as_ref().clone()));
      }
      return Some((ptr, var_info.var_type));
    }
    if let Some((global_id, ir_type)) = self.lookup_imported_global(name) {
      let ptr = self.builder.global_addr(global_id);
      return Some((ptr, ir_type));
    }
    None
  }

  /// Resolve a dynamic-array operand — a variable/global or a (possibly partial)
  /// index of a jagged array — to its descriptor address and array type.
  fn dynamic_array_operand_storage(
    &mut self,
    expr: &Expr,
  ) -> CompileResult<Option<(ValueId, IrType)>> {
    match expr {
      Expr::Grouped(inner) => self.dynamic_array_operand_storage(inner),
      Expr::ArrayIndex(index) => {
        let Some((descriptor, array_type)) = self.dynamic_array_operand_storage(&index.array)?
        else {
          return Ok(None);
        };
        let (address, value_type) = self.dynamic_array_index_walk(
          descriptor,
          &array_type,
          &index.indices,
          &index.location,
        )?;
        // Only a stopping layer that is itself an array denotes storage: a full
        // index yields an element, not a descriptor.
        Ok(matches!(value_type, IrType::DynamicArray { .. }).then_some((address, value_type)))
      }
      Expr::MemberAccess(access)
        if access.member.node == "dimensions"
          && is_array_type_str(Self::effective_type_spelling(
            &self.lookup_expr_type(&access.object),
          )) =>
      {
        // `.dimensions` builds a fresh owning rank-1 `array of u64` in a frame
        // slot. Resolving it as storage lets the introspection result be
        // indexed, measured, or passed on like any other array value; the
        // statement's end releases the payload unless a consumer moves it.
        let type_str = self.lookup_expr_type(expr);
        if type_str.is_empty() || type_str == "unknown" {
          return Ok(None);
        }
        let array_type = self.type_string_to_ir_type(&type_str);
        if !matches!(array_type, IrType::DynamicArray { .. }) {
          return Ok(None);
        }
        let slot = self.generate_dimensions_array(&access.object)?;
        self.register_owned_temp_as(slot, array_type.clone());
        Ok(Some((slot, array_type)))
      }
      _ => {
        if let Some((ptr, ty)) = self.dynamic_array_name_storage(expr)
          && matches!(ty, IrType::DynamicArray { .. })
        {
          return Ok(Some((ptr, ty)));
        }
        // A fixed array (or any other value) is not dynamic-array storage; its
        // indexing is the compile-time-extent path.
        if let Expr::MemberAccess(_) = expr {
          let type_str = self.lookup_expr_type(expr);
          if !type_str.is_empty() && type_str != "unknown" {
            let declared = self.type_string_to_ir_type(&type_str);
            // An owning array field's bytes are descriptor words at its ABI
            // offset. Read the field as a by-value descriptor anyway: the slot
            // owns nothing and its `ptr` word still addresses the container's
            // payload, so element reads, writes, `ref to`, and introspection all
            // see the origin (LDP-0003 §2.1.8). An rvalue struct falls through
            // to the materialisation below.
            if matches!(declared, IrType::DynamicArray { .. }) {
              let value = self.try_generate_expr_with_resolved_type(expr, Some(&declared))?;
              let descriptor = match self.get_value_type(value) {
                IrType::DynamicArray { .. } => value,
                IrType::Ptr(_) => self.builder.load(value, declared.clone()),
                other => {
                  return Err(CompileError::Generic(format!(
                    "a dynamic-array field read produced '{other}'"
                  )));
                }
              };
              let slot = self.builder.alloca(declared.clone());
              self.builder.store(descriptor, slot);
              return Ok(Some((slot, declared)));
            }
            // A reference-typed field reads as its target array: the field value is
            // the 8-byte pointer to a descriptor copy (LDP-0003 §3.1.4).
            if let IrType::Reference { target } = &declared
              && matches!(target.as_ref(), IrType::DynamicArray { .. })
            {
              let value = self.try_generate_expr_with_resolved_type(expr, Some(&declared))?;
              return Ok(Some((value, target.as_ref().clone())));
            }
          }
        }
        if self.is_dynamic_array_lvalue(expr) {
          return Ok(None);
        }
        // An rvalue array (a call result, say) has no storage: materialise its
        // descriptor in a frame slot so the value can be indexed or measured,
        // and let the statement's end release the payload (LDP-0003 §3.1.2). A
        // transient reference (`ref to x`) also has no storage, but it points at
        // a borrowed descriptor copy that must not be released.
        let type_str = self.lookup_expr_type(expr);
        if type_str.is_empty() || type_str == "unknown" {
          return Ok(None);
        }
        let declared_type = self.type_string_to_ir_type(&type_str);
        let (array_type, borrowed) = match declared_type {
          IrType::Reference { target } => match *target {
            array @ IrType::DynamicArray { .. } => (array, true),
            _ => return Ok(None),
          },
          other => (other, false),
        };
        if !matches!(array_type, IrType::DynamicArray { .. }) {
          return Ok(None);
        }
        let hint = if borrowed {
          IrType::reference(array_type.clone())
        } else {
          array_type.clone()
        };
        let value = self.try_generate_expr_with_resolved_type(expr, Some(&hint))?;
        if borrowed {
          // A reference value is the address of a descriptor copy — the same
          // representation a `ref of array` variable holds — so it *is* the
          // descriptor address. Loading it would yield the descriptor value,
          // which has no address to walk the payload from (LDP-0003 §3.1.4).
          return Ok(Some((value, array_type)));
        }
        let descriptor_value = if matches!(
          self.get_value_type(value),
          IrType::Ptr(_) | IrType::Reference { .. }
        ) {
          self.builder.load(value, array_type.clone())
        } else {
          value
        };
        let slot = self.builder.alloca(array_type.clone());
        self.builder.store(descriptor_value, slot);
        // A `value of` a stored optional reads a payload the optional owns, so
        // the descriptor is only copied into a slot for addressing; releasing it
        // here would free the origin's buffer (LDP-0003 §3.1.2).
        if !self.expr_reads_stored_owning_value(expr) && !self.is_statement_temp(descriptor_value) {
          self.register_owned_temp(descriptor_value);
        }
        Ok(Some((slot, array_type)))
      }
    }
  }

  /// Load the per-dimension count words (`u64`) of dynamic-array storage.
  ///
  /// Returns `None` when the expression is not an array. An rvalue array is
  /// materialised into a frame slot and registered as a statement temporary
  /// (LDP-0003 §3.1.2).
  fn dynamic_array_count_words(
    &mut self,
    expr: &Expr,
  ) -> CompileResult<Option<(Vec<ValueId>, u64)>> {
    let Some((descriptor, storage_type)) = self.dynamic_array_storage(expr)? else {
      return Ok(None);
    };
    let IrType::DynamicArray { rank, .. } = &storage_type else {
      return Ok(None);
    };
    let Some(fields) = crate::ir::dynamic_array_descriptor_fields(*rank) else {
      return Ok(None);
    };
    let mut words = Vec::with_capacity(*rank as usize);
    for dimension in 1..=*rank {
      let field_name = if *rank == 1 {
        "count".to_string()
      } else {
        format!("count_{dimension}")
      };
      let Some(field) = fields.iter().find(|field| field.name == field_name) else {
        return Ok(None);
      };
      let address = self.add_descriptor_offset(descriptor, field.offset);
      words.push(self.builder.load(address, IrType::U64));
    }
    Ok(Some((words, *rank)))
  }

  /// Generate `.elements` (LDP-0003 §4.2.14): the total element count.
  ///
  /// A dynamic array reads its count word(s) at run time; an rvalue array is
  /// materialised into a statement temporary first.
  fn generate_array_elements(&mut self, operand: &Expr) -> CompileResult<ValueId> {
    if let Some((count, _element_size)) = self.try_load_dynamic_array_count(operand)? {
      return Ok(count);
    }
    let type_str = self.lookup_expr_type(operand);
    if is_array_type_str(&type_str) {
      return Err(CompileError::Generic(format!(
        "`.elements` on an array value with type '{type_str}' has no descriptor to read"
      )));
    }
    Err(CompileError::Generic(format!(
      "`.elements` requires an array, got '{type_str}'"
    )))
  }

  /// Generate `.rank` (LDP-0003 §2.1.3): the number of dimensions.
  ///
  /// The rank is fixed by the static type, so this folds to a constant; the
  /// descriptor's `rank` word is not read. Resolving the operand as storage
  /// first keeps the error behaviour identical to `.elements` (an array value
  /// with no descriptor is reported instead of silently returning a constant)
  /// and materialises an rvalue array as a statement temporary.
  fn generate_array_rank(&mut self, operand: &Expr) -> CompileResult<ValueId> {
    let Some((_descriptor, storage_type)) = self.dynamic_array_storage(operand)? else {
      let type_str = self.lookup_expr_type(operand);
      return Err(CompileError::Generic(format!(
        "`.rank` on an array value with type '{type_str}' has no descriptor to read"
      )));
    };
    let IrType::DynamicArray { rank, .. } = &storage_type else {
      let type_str = self.lookup_expr_type(operand);
      return Err(CompileError::Generic(format!(
        "`.rank` requires an array, got '{type_str}'"
      )));
    };
    Ok(self.builder.const_uint(IrType::U64, *rank))
  }

  /// Generate `.ptr` (LDP-0003 §2.1.3, §3.1.4): the address of the element
  /// buffer. This is the descriptor's first word, for every rank.
  ///
  /// The property is read-only, so reading it is the FFI idiom
  /// `c_sum(xs.ptr, xs.elements)`; writing it would fabricate a descriptor.
  fn generate_array_ptr(&mut self, operand: &Expr) -> CompileResult<ValueId> {
    let Some((descriptor, storage_type)) = self.dynamic_array_storage(operand)? else {
      let type_str = self.lookup_expr_type(operand);
      return Err(CompileError::Generic(format!(
        "`.ptr` on an array value with type '{type_str}' has no descriptor to read"
      )));
    };
    if !matches!(storage_type, IrType::DynamicArray { .. }) {
      let type_str = self.lookup_expr_type(operand);
      return Err(CompileError::Generic(format!(
        "`.ptr` requires an array, got '{type_str}'"
      )));
    }
    Ok(self.builder.load(descriptor, IrType::raw_ptr()))
  }

  /// Generate `.capacity` (LDP-0003 §2.1.3): the number of element slots the
  /// buffer has room for. Only a rank-1 array has spare capacity; a rectangular
  /// array is always compact, so the property does not exist there and
  /// semantic analysis rejects it before this point.
  fn generate_array_capacity(&mut self, operand: &Expr) -> CompileResult<ValueId> {
    let Some((descriptor, storage_type)) = self.dynamic_array_storage(operand)? else {
      let type_str = self.lookup_expr_type(operand);
      return Err(CompileError::Generic(format!(
        "`.capacity` on an array value with type '{type_str}' has no descriptor to read"
      )));
    };
    let IrType::DynamicArray { rank, .. } = &storage_type else {
      let type_str = self.lookup_expr_type(operand);
      return Err(CompileError::Generic(format!(
        "`.capacity` requires an array, got '{type_str}'"
      )));
    };
    if *rank != 1 {
      return Err(CompileError::Generic(format!(
        "`.capacity` is only defined on a rank-1 array, got rank {rank}"
      )));
    }
    let fields = match crate::ir::dynamic_array_descriptor_fields(1) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank 1"),
    };
    let capacity = match fields.iter().find(|field| field.name == "capacity") {
      Some(field) => field,
      None => ice!("rank-1 dynamic-array descriptor has no 'capacity' field"),
    };
    let address = self.add_descriptor_offset(descriptor, capacity.offset);
    Ok(self.builder.load(address, IrType::U64))
  }

  /// Generate `.dimensions` (LDP-0003 §4.2.14): an owning rank-1 `array of u64`
  /// holding the per-dimension extents, in order.
  ///
  /// The descriptor lives in a frame slot and its payload is heap-allocated, so
  /// the result is a temporary the caller owns. `is_dimensions_expr` marks the
  /// consumers that release it directly: a `var` binding (after its deep copy)
  /// and a plain `write`. Other consumers (indexing, `size of`, a by-value
  /// argument) reach it through `dynamic_array_operand_storage`, which
  /// registers it as a statement temporary; a returned `.dimensions` transfers
  /// its payload to the caller.
  fn generate_dimensions_array(&mut self, operand: &Expr) -> CompileResult<ValueId> {
    let extents = match self.dynamic_array_count_words(operand)? {
      Some((words, _rank)) => words,
      None => {
        let type_str = self.lookup_expr_type(operand);
        return Err(CompileError::Generic(format!(
          "`.dimensions` requires array storage with a descriptor, got '{type_str}'"
        )));
      }
    };
    if extents.is_empty() {
      return Err(CompileError::Generic(
        "`.dimensions` requires an array with at least one dimension".to_string(),
      ));
    }
    if !self.builder.module().has_extern_func("__lale_malloc_u64") {
      return Err(CompileError::Generic(
        "`__lale_malloc_u64` is not declared in this module, so `.dimensions` cannot \
         allocate its array"
          .to_string(),
      ));
    }

    let dimension_count = extents.len() as u64;
    let descriptor_type = IrType::dynamic_array(IrType::U64, 1);
    let slot = self.builder.alloca(descriptor_type);

    // The dimensions array is itself rank 1, so its descriptor uses the
    // canonical rank-1 field table.
    let descriptor_fields = match crate::ir::dynamic_array_descriptor_fields(1) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank 1"),
    };
    let field_offset = |name: &str| -> u64 {
      match descriptor_fields.iter().find(|field| field.name == name) {
        Some(field) => field.offset,
        None => ice!("dynamic-array descriptor for rank 1 has no '{name}' field"),
      }
    };

    let bytes = self.builder.const_uint(IrType::U64, dimension_count * 8);
    let payload =
      self.emit_checked_alloc_at(bytes, "allocating a `.dimensions` array", None, 0, 0, &[])?;
    for (index, extent) in extents.iter().enumerate() {
      let offset = self.builder.const_int(IrType::I64, (index as i64) * 8);
      let address = self.builder.add(payload, offset, IrType::raw_ptr());
      self.builder.store(*extent, address);
    }

    self.builder.store(payload, slot);
    let rank_word = self.builder.const_uint(IrType::U64, 1);
    let rank_address = self.add_descriptor_offset(slot, field_offset("rank"));
    self.builder.store(rank_word, rank_address);
    let count_word = self.builder.const_uint(IrType::U64, dimension_count);
    let count_address = self.add_descriptor_offset(slot, field_offset("count"));
    self.builder.store(count_word, count_address);
    let capacity_word = self.builder.const_uint(IrType::U64, dimension_count);
    let capacity_address = self.add_descriptor_offset(slot, field_offset("capacity"));
    self.builder.store(capacity_word, capacity_address);
    Ok(slot)
  }

  /// True when `expr` produces a fresh owning dynamic array whose consumer must
  /// release it. Today only `.dimensions` on an array does; a user field of the
  /// same name is ordinary storage (LDP-0003 §2.1.11).
  fn is_dimensions_expr(&self, expr: &Expr) -> bool {
    match expr {
      Expr::MemberAccess(access) => {
        access.member.node == "dimensions"
          && is_array_type_str(Self::effective_type_spelling(
            &self.lookup_expr_type(&access.object),
          ))
      }
      Expr::Grouped(inner) => self.is_dimensions_expr(inner),
      _ => false,
    }
  }

  /// Define a variable.
  ///
  /// Globals (`global_id` set) are registered in the global scope (the first
  /// entry); function locals go into the current function scope (the last
  /// entry). This keeps the two-scope model intact even when a synthetic
  /// `main` function is pushed on top of the global scope.
  ///
  /// Exception: suite-scope globals (mangled `suite::name`) are registered in
  /// the current suite scope (the last entry at the time suite declarations are
  /// generated), so case bodies and suite functions resolve them by simple name
  /// while the IR global itself keeps the mangled, collision-free name.
  fn define_var(
    &mut self,
    name: String,
    allocation: ValueId,
    var_type: IrType,
    global_id: Option<GlobalId>,
  ) {
    let is_suite_global = global_id.is_some() && self.suite_scope_name.is_some();
    let scope = if global_id.is_some() && !is_suite_global {
      self.scope_stack.first_mut()
    } else {
      self.scope_stack.last_mut()
    };
    // Record the name into the sibling-defined set so a later sibling branch
    // reuses this slot (definite-assignment join).
    if let Some(sibling) = self.sibling_defined.last_mut() {
      sibling.insert(name.clone());
    }
    if let Some(scope) = scope {
      scope.insert(
        name,
        VarInfo {
          allocation,
          var_type: var_type.clone(),
          global_id,
        },
      );
    }
    // Track suite globals separately so their text data can be freed at program
    // exit even though the suite scope map is popped before the epilogue.
    if is_suite_global && let Some(gid) = global_id {
      self.suite_globals.push((gid, var_type));
    }
  }

  /// Target type of a `pointer to <variable>` initializer, resolved from the
  /// IR scope map. Unlike the symbol-DB lookup this sees suite globals and
  /// test-case locals, whose global address value is an untyped raw pointer.
  fn pointer_target_type_from_initializer(&self, value_expr: &Expr) -> Option<IrType> {
    let Expr::Unary(unary) = value_expr else {
      return None;
    };
    if !matches!(unary.operator, UnaryOp::PointerTo) {
      return None;
    }
    let Expr::Identifier(ident) = unary.operand.as_ref() else {
      return None;
    };
    let name = ident.name();
    if let Some(info) = self.lookup_var(name) {
      return Some(info.var_type);
    }
    self.lookup_var_ir_type_from_symbols(name)
  }

  /// Look up pointer type information from the semantic analyzer.
  /// If a pointer variable's target type is known, returns the IR type for that target.
  /// Otherwise returns None.
  fn get_pointer_target_type_from_semantic_analysis(&self, var_name: &str) -> Option<IrType> {
    if let Some(manager) = &self.symbol_manager {
      // Get the symbol for this variable from the symbol manager
      if let Ok(Some(symbol)) = manager.lookup_var_symbol(var_name) {
        // Check if this pointer has a known target type
        if let Some(target_var_name) = &symbol.pointer_to_type {
          // Look up the target variable to get its type
          if let Ok(Some(target_symbol)) = manager.lookup_var_symbol(target_var_name) {
            // Convert the target type string to IR type
            return Some(self.type_string_to_ir_type(&target_symbol.data_type));
          }
        }
      }
    }
    None
  }

  /// Resolve the type of an expression using the symbol manager.
  fn lookup_expr_type(&self, expr: &Expr) -> String {
    // Handle binary expressions
    if let Expr::Binary(bin) = expr {
      // Comparison ops always return bool
      if matches!(
        bin.operator,
        BinaryOp::Eq
          | BinaryOp::NotEq
          | BinaryOp::Lt
          | BinaryOp::Gt
          | BinaryOp::LtEq
          | BinaryOp::GtEq
      ) {
        return "bool".to_string();
      }
      // Logical ops return bool
      if matches!(bin.operator, BinaryOp::Or | BinaryOp::And | BinaryOp::Xor) {
        return "bool".to_string();
      }
      // Dot product: vecN<T> · vecN<T> → T (extract inner scalar type), and
      // array · array → the element type (LDP-0003 §3.7).
      if bin.operator == BinaryOp::Dot {
        let left_type = self.lookup_expr_type(&bin.left);
        if left_type != "unknown" {
          if let Some(element) = TypeInference::dynamic_array_element_type(&left_type) {
            return element.to_string();
          }
          if let Some(inner) = left_type.find('<')
            && left_type.ends_with('>')
          {
            return left_type[inner + 1..left_type.len() - 1].to_string();
          }
          return left_type;
        }
        // Left is unknown, try right side
        let right_type = self.lookup_expr_type(&bin.right);
        if right_type != "unknown" {
          if let Some(element) = TypeInference::dynamic_array_element_type(&right_type) {
            return element.to_string();
          }
          if let Some(inner) = right_type.find('<')
            && right_type.ends_with('>')
          {
            return right_type[inner + 1..right_type.len() - 1].to_string();
          }
          return right_type;
        }
        return "unknown".to_string();
      }
      // Cross product keeps the operand type (LDP-0003 §3.7).
      if bin.operator == BinaryOp::Cross {
        return self.lookup_expr_type(&bin.left);
      }
      // Pow: result type is the base (left) type
      if bin.operator == BinaryOp::Pow {
        return self.lookup_expr_type(&bin.left);
      }
      // Arithmetic and bitwise ops: result type matches operands.
      // Try left first (which is the authoritative side per semantic analysis).
      // If left is unknown (e.g. a bare literal), try right.
      if matches!(
        bin.operator,
        BinaryOp::Mul
          | BinaryOp::Add
          | BinaryOp::Sub
          | BinaryOp::Div
          | BinaryOp::HadamardDiv
          | BinaryOp::Mod
          | BinaryOp::BitAnd
          | BinaryOp::BitOr
          | BinaryOp::BitXor
          | BinaryOp::UnsignedLeftShift
          | BinaryOp::UnsignedRightShift
          | BinaryOp::SignedLeftShift
          | BinaryOp::SignedRightShift
      ) {
        let left_type = self.lookup_expr_type(&bin.left);
        if left_type != "unknown" {
          // Matrix × vector yields a rank-1 array, so the left operand's rank-2
          // spelling would misdescribe the result (LDP-0003 §3.7). An array
          // literal operand has no type string; its nesting supplies the rank.
          if bin.operator == BinaryOp::Mul
            && TypeInference::dynamic_array_rank(&left_type) == Some(2)
          {
            let right_type = self.lookup_expr_type(&bin.right);
            let right_rank = TypeInference::dynamic_array_rank(&right_type)
              .or_else(|| Self::literal_array_rank(&bin.right));
            if right_rank == Some(1)
              && let Some(element) = TypeInference::dynamic_array_element_type(&left_type)
            {
              return TypeInference::render_array_type(1, element);
            }
          }
          return left_type;
        }
        return self.lookup_expr_type(&bin.right);
      }
      // For other binary ops, fall through to identifier lookup
    }
    // A string literal is `text`, whether or not it embeds values.
    if matches!(expr, Expr::StringLiteral(_)) {
      return "text".to_string();
    }
    // A raw-bytes literal is `byte` for a single byte and `binary` otherwise.
    if let Expr::BinaryLiteral(lit) = expr {
      return if lit.bytes.len() == 1 {
        "byte".to_string()
      } else {
        "binary".to_string()
      };
    }
    // `transpose` is a built-in array operation: a rank-2 operand gives a rank-2
    // result of the same element type (LDP-0003 §3.7).
    if let Expr::FnCallExpr(fc) = expr
      && fc
        .target
        .node
        .last()
        .is_some_and(|name| name == "transpose")
    {
      let argument_type = match fc.arguments.first() {
        Some(argument) => self.lookup_expr_type(argument),
        None => "unknown".to_string(),
      };
      if TypeInference::dynamic_array_rank(&argument_type) == Some(2)
        && let Some(element) = TypeInference::dynamic_array_element_type(&argument_type)
      {
        return TypeInference::render_array_type(2, element);
      }
      return "unknown".to_string();
    }
    // `determinant` gives the element type; `inverse` gives the optional form of
    // the rank-2 array (LDP-0003 §3.7).
    if let Expr::FnCallExpr(fc) = expr
      && let Some(operation) = fc.target.node.last().map(|name| name.as_str())
      && matches!(operation, "determinant" | "inverse")
    {
      let argument_type = match fc.arguments.first() {
        Some(argument) => self.lookup_expr_type(argument),
        None => "unknown".to_string(),
      };
      if TypeInference::dynamic_array_rank(&argument_type) == Some(2)
        && let Some(element) = TypeInference::dynamic_array_element_type(&argument_type)
      {
        return if operation == "determinant" {
          element.to_string()
        } else {
          format!("{}?", TypeInference::render_array_type(2, element))
        };
      }
      return "unknown".to_string();
    }
    // The built-in `abs` returns its argument's type.
    if let Expr::FnCallExpr(fc) = expr
      && fc.target.node.last().is_some_and(|name| name == "abs")
      && self.is_builtin_abs()
    {
      return match fc.arguments.first() {
        Some(argument) => self.lookup_expr_type(argument),
        None => "unknown".to_string(),
      };
    }
    if let Expr::IndirectCall(call) = expr {
      let target_type = self.lookup_expr_type(&call.target);
      if let Some(info) =
        crate::semantic_analysis::type_compatibility::parse_function_type_info(&target_type)
      {
        return match info.return_type {
          Some(return_type) => return_type,
          None => "nothing".to_string(),
        };
      }
      return "unknown".to_string();
    }
    // Handle function calls: look up the function's return type
    if let Expr::FnCallExpr(fc) = expr
      && let Some(fn_name) = fc.target.node.first()
      && let Some(manager) = &self.symbol_manager
      && let Some(symbol) = self.lookup_symbol_any_scope(manager, fn_name)
    {
      return symbol.data_type;
    }
    // A type constructor (`Sample(...)`) builds a value of that type. It is not
    // a function, so the symbol lookup above misses it, and an `inline` field
    // read needs the struct type to reach its layout (LDP-0003 §3.2.2).
    if let Expr::FnCallExpr(fc) = expr
      && let Some(type_name) = fc.target.node.last()
      && self.type_layouts.contains_key(type_name)
    {
      return type_name.clone();
    }
    // Handle indexing: each dynamic-array layer consumes its own rank of
    // indices, and a partial index leaves a lower-rank rectangular array
    // (LDP-0003 §2.1.7). Without this, the identifier fallback below would
    // report the array's own type for an element expression.
    if let Expr::ArrayIndex(idx_expr) = expr {
      let array_type = self.lookup_expr_type(&idx_expr.array);
      return TypeInference::index_result_type(&array_type, idx_expr.indices.len());
    }
    // Handle optional expressions
    if matches!(expr, Expr::NothingExpr) {
      return "?".to_string();
    }
    // Lexicon expressions (LDP-0005 §3): a lookup yields the optional value
    // type, membership yields bool, and a literal's type comes from its first
    // entry when no declared context is available.
    if let Expr::KeyIn(key_in) = expr {
      let container_type = self.lookup_expr_type(&key_in.container);
      return match reference_lexicon_type_parts(&container_type)
        .or_else(|| lexicon_type_parts(&container_type))
      {
        Some((_key, value)) => format!("{value}?"),
        None => "unknown".to_string(),
      };
    }
    if matches!(expr, Expr::Exists(_)) {
      return "bool".to_string();
    }
    if let Expr::LexiconLiteral(lit) = expr {
      if let Some(first) = lit.entries.first() {
        let value = self.lookup_expr_type(&first.value);
        return format!("lexicon of text to {value}");
      }
      return "unknown".to_string();
    }
    if let Expr::Grouped(inner) = expr {
      return self.lookup_expr_type(inner);
    }
    // The IR scope is authoritative for identifiers: it carries the actual type
    // of locals and parameters, while the symbol manager can resolve a same-named
    // global-scope symbol from elsewhere (a stdlib helper, for example).
    if let Expr::Identifier(id) = expr {
      let name = if id.path.len() > 1 && self.enum_types.contains(&id.path[0]) {
        id.path.last().cloned().unwrap_or_default()
      } else {
        id.path.join(".")
      };
      if let Some(info) = self.lookup_var(&name) {
        // An enum variable carries either the enum type itself or — while a
        // variant value is in flight — the variant type. Both answer their
        // source type directly. Consulting the symbol manager for them would
        // let a same-named global (a variable of another type at global scope)
        // shadow the local, which silently sends an enum `switch` down the
        // open-value path and drops every arm.
        if let Some(enum_spelling) = self.enum_source_type_of(&info.var_type) {
          return enum_spelling;
        }
        return self.ir_type_to_source_spelling(&info.var_type);
      }
    }
    // Handle type conversions: type is the target type
    if let Expr::Conversion(conv) = expr {
      return crate::semantic_analysis::type_compatibility::TypeInference::type_name_to_string(
        &conv.target_type,
      );
    }
    // Handle unary operators with a well-defined result type.
    if let Expr::Unary(un) = expr {
      match un.operator {
        UnaryOp::SizeOf => return "u64".to_string(),
        UnaryOp::TypeOf | UnaryOp::UnitOf => return "text".to_string(),
        UnaryOp::Not => {
          // Component-wise `not` on an array keeps the array type (§3.7).
          let operand = self.lookup_expr_type(&un.operand);
          return if TypeInference::dynamic_array_rank(&operand).is_some() {
            operand
          } else {
            "bool".to_string()
          };
        }
        UnaryOp::PointerTo => {
          if let Some(manager) = self.symbol_manager
            && let Some(qualified) = manager.pointer_resolution(&un.location)
            && let Ok(Some(record)) = manager.lookup_function_record(&qualified)
          {
            return Self::function_record_type_string(&record);
          }
          return "pointer".to_string();
        }
        UnaryOp::RefTo => {
          if Self::static_text_literal(&un.operand).is_some() {
            return "readonly ref of text".to_string();
          }
          if self.is_inline_field_read(&un.operand) {
            return self.lookup_expr_type(&un.operand);
          }
          let operand = self.lookup_expr_type(&un.operand);
          return format!("ref of {operand}");
        }
        UnaryOp::CopyOf => {
          let operand = self.lookup_expr_type(&un.operand);
          return match TypeInference::strip_reference_prefix(&operand) {
            Some((_, inner)) => inner.to_string(),
            None => operand,
          };
        }
        UnaryOp::ValueAt => {
          // Safe `value at r` reads the reference's target type (LDP-0013
          // §3.1.4), so later consumers see the target rather than `ref of T`.
          let operand = self.lookup_expr_type(&un.operand);
          return match TypeInference::strip_reference_prefix(&operand) {
            Some((_readonly, target)) => target.to_string(),
            None => "unknown".to_string(),
          };
        }
        UnaryOp::ValueOf => {
          // `value of T?` → `T` (strip the optional marker).
          let inner = self.lookup_expr_type(&un.operand);
          return if let Some(stripped) = inner.strip_suffix('?') {
            stripped.to_string()
          } else {
            inner
          };
        }
        // Neg, Invert, and other unary ops preserve the operand type.
        _ => return self.lookup_expr_type(&un.operand),
      }
    }
    // Handle member access: resolve the field type from the object's type definition.
    if let Expr::MemberAccess(acc) = expr {
      let object_type = self.lookup_expr_type(&acc.object);
      // An `inline` array field reads as a **reference** over its own bytes
      // (LDP-0003 §3.2.2): `ref of array of T` / `ref of ND array of T`.
      if let Some(field_ir) = self.inline_field_ir_type(&object_type, &acc.member.node) {
        return self.fixed_array_reference_spelling(&field_ir);
      }
      // A reference is read through for its target's members: `r.bytes` on a
      // `ref of text` is the text's `bytes` word (LDP-0003 §3.1.4).
      let object_type = match TypeInference::strip_reference_prefix(&object_type) {
        Some((_readonly, inner)) => inner.to_string(),
        None => object_type,
      };
      if is_array_type_str(&object_type) {
        return match acc.member.node.as_str() {
          "elements" => "u64".to_string(),
          "dimensions" => "array of u64".to_string(),
          "rank" => "u64".to_string(),
          "ptr" => "pointer".to_string(),
          "capacity" => "u64".to_string(),
          _ => "unknown".to_string(),
        };
      }
      if is_lexicon_type_str(&object_type) {
        return match acc.member.node.as_str() {
          "elements" => "u64".to_string(),
          _ => "unknown".to_string(),
        };
      }
      if let Some(manager) = &self.symbol_manager
        && let Some(type_info) = manager.lookup_type(&object_type)
        && let Some((_, field_type, _, _, _)) = type_info
          .fields
          .iter()
          .find(|(name, _, _, _, _)| name == &acc.member.node)
      {
        return field_type.clone();
      }
      return "unknown".to_string();
    }
    // Fallback: extract identifier name and look up across all scopes
    if let Some(name) = self.find_first_identifier(expr)
      && let Some(manager) = self.symbol_manager
      && let Some(symbol) = self.lookup_symbol_any_scope(manager, &name)
    {
      return symbol.data_type;
    }
    "unknown".to_string()
  }

  /// Look up a symbol by name across all scopes (global + function).
  fn lookup_symbol_any_scope(
    &self,
    manager: &crate::semantic_analysis::SqliteSymbolManager,
    name: &str,
  ) -> Option<crate::ast::Symbol> {
    // Try global scope first
    let global_table = manager.get_symbol_table(VarScope::Global);
    if let Some(symbol) = global_table.get(name) {
      return Some(symbol.clone());
    }
    // Search all function scopes
    let all_tables = manager
      .get_all_symbol_tables()
      .unwrap_or_else(|e| ice!("get_all_symbol_tables failed: {e}"));
    for (scope, table) in &all_tables {
      if matches!(scope, VarScope::Function { .. })
        && let Some(symbol) = table.get(name)
      {
        return Some(symbol.clone());
      }
    }
    None
  }

  /// Find the first identifier in an expression tree.
  fn find_first_identifier(&self, expr: &Expr) -> Option<String> {
    let mut result = None;
    self.for_each_identifier(expr, &mut |name| {
      if result.is_none() {
        result = Some(name.to_string());
      }
    });
    result
  }

  /// Visit all identifiers in an expression tree.
  fn for_each_identifier(&self, expr: &Expr, f: &mut dyn FnMut(&str)) {
    match expr {
      Expr::Identifier(id) => f(id.name()),
      Expr::Binary(bin) => {
        self.for_each_identifier(&bin.left, f);
        self.for_each_identifier(&bin.right, f);
      }
      Expr::Unary(un) => self.for_each_identifier(&un.operand, f),
      Expr::Conversion(conv) => self.for_each_identifier(&conv.operand, f),
      Expr::ArrayIndex(ai) => self.for_each_identifier(&ai.array, f),
      Expr::MemberAccess(ma) => self.for_each_identifier(&ma.object, f),
      Expr::FnCallExpr(fc) => {
        for arg in &fc.arguments {
          self.for_each_identifier(arg, f);
        }
      }
      _ => {}
    }
  }

  // ==================== Optional type helpers ====================

  /// Return the struct name for an optional type (e.g., `optional_f64`).
  /// Ensure the optional struct type is registered in the module.
  fn ensure_optional_struct(&mut self, inner_type: &IrType) -> String {
    let name = crate::ir::optional_struct_name(inner_type);
    // Check module's struct map — avoid duplicate registration
    if self.builder.module().struct_def(&name).is_none() {
      let mut def = crate::ir::module::StructDef::new(&name);
      def.add_field("is_present", IrType::Bool);
      def.add_field("value", inner_type.clone());
      self.builder.module_mut().add_struct(def);
    }
    name
  }

  /// Wrap a concrete value as an optional: `{is_present: true, value}`.
  fn build_optional_wrap(&mut self, value: ValueId, inner_type: &IrType) -> ValueId {
    let name = self.ensure_optional_struct(inner_type);
    let is_present = self.builder.const_bool(true);
    self
      .builder
      .build_struct_value(&name, vec![is_present, value])
  }

  /// Wrap a non-optional assignment value when the target is an optional, so
  /// `o = 5` stores a present optional instead of overwriting the presence
  /// flag. An existing optional (`o = q`, `o = nothing`) is stored as it is.
  /// This matches initialisation (TODO.md [T-056]; §8.2.1 D9).
  fn coerce_optional_assignment(&mut self, value: ValueId, target: &IrType) -> ValueId {
    let IrType::Optional(inner) = target else {
      return value;
    };
    let value_type = self.get_value_type(value);
    if matches!(value_type, IrType::Optional(_)) || Self::is_optional_struct_type(&value_type) {
      value
    } else {
      let wrapped = self.build_optional_wrap(value, inner);
      // The wrapper now owns the payload's buffers. An owning rvalue was
      // registered as a statement temporary; releasing it at statement end
      // would free the bytes the stored optional still points at.
      self.take_statement_temp(value);
      wrapped
    }
  }

  /// Build a nothing optional: `{is_present: false, zero_init}` for scalar
  /// payloads, or a first-class `none` value for composite payloads.
  ///
  /// The IR constant set has typed zero constants only for scalars. A composite
  /// payload (`text`, `%Pair`, a descriptor) has no such constant, so the absent
  /// value is built with `none`: an absent optional's payload is never read, and
  /// `none` carries no payload at all. Emitting `const %Pair 0` instead would
  /// name a constant the interpreter cannot materialise.
  fn build_optional_none(&mut self, inner_type: &IrType) -> ValueId {
    if !Self::has_ir_zero_constant(inner_type) {
      return self.builder.none(inner_type.clone());
    }
    let name = self.ensure_optional_struct(inner_type);
    let is_present = self.builder.const_bool(false);
    let zero_init = self.builder.const_int(inner_type.clone(), 0);
    self
      .builder
      .build_struct_value(&name, vec![is_present, zero_init])
  }

  /// True when `const <ty> 0` is a constant the IR can represent and the
  /// interpreter can materialise (see `Instruction::ConstInt`).
  fn has_ir_zero_constant(ty: &IrType) -> bool {
    matches!(
      ty,
      IrType::I8
        | IrType::I16
        | IrType::I32
        | IrType::I64
        | IrType::U8
        | IrType::U16
        | IrType::U32
        | IrType::U64
        | IrType::Byte
        | IrType::F16
        | IrType::F32
        | IrType::F64
        | IrType::Char
        | IrType::Ptr(_)
    )
  }

  /// Extract the is_present tag from an optional value.
  fn extract_optional_tag(&mut self, opt_val: ValueId, inner_type: &IrType) -> ValueId {
    let name = self.ensure_optional_struct(inner_type);
    self.builder.extract_field(opt_val, &name, 0, IrType::Bool)
  }

  /// Check if an IR type represents a struct-based optional (struct name starts with "optional_").
  fn is_optional_struct_type(ty: &IrType) -> bool {
    if let IrType::Struct { name } = ty {
      name.starts_with("optional_")
    } else {
      false
    }
  }

  /// Look up the physical unit of an expression.
  ///
  /// Returns `Some("")` for a unitless expression and `None` when the unit is
  /// unknown (no shape map for a shape-dependent unit, or no symbol to resolve),
  /// so callers can tell "no unit" apart from "unit not determined".
  fn lookup_expr_unit(&self, expr: &Expr) -> Option<String> {
    // The symbol manager's current scope is global during IR generation, so a
    // local array is not resolvable through `UnitComputer`'s identifier path.
    // Resolve the introspection unit from the IR's own type information first:
    // `.elements`, `.dimensions`, and `.capacity` are counts of elements
    // (LDP-0003 §2.1.3, §4.2.14). `.rank` stays unitless.
    if let Expr::MemberAccess(acc) = expr
      && matches!(
        acc.member.node.as_str(),
        "elements" | "dimensions" | "capacity"
      )
      && is_array_type_str(Self::effective_type_spelling(
        &self.lookup_expr_type(&acc.object),
      ))
    {
      return Some("elements".to_string());
    }

    // Use UnitComputer for full expression unit analysis (handles `v^2`, `m * v`, etc.)
    // Falls back to searching all function scopes via lookup_var_unit when needed.
    if let Some(manager) = self.symbol_manager {
      use crate::semantic_analysis::unit_computer::UnitComputer;
      use std::collections::HashMap;
      let mut errors = Vec::new();
      // IR generation has no shape map: extents are values, not part of the
      // symbol table. A shape-dependent unit (`determinant` of a unit-bearing
      // matrix) therefore resolves to `Unknown` here and the unit is omitted;
      // `debug` prints the type alone. Every other expression unit is
      // unaffected.
      let no_extents: HashMap<String, Option<Vec<u64>>> = HashMap::new();
      let mut computer = UnitComputer::new(manager, &no_extents, &mut errors);
      let unit = computer.expr_unit(expr);
      return match unit {
        crate::ast::definitions::ExprUnit::Unit(u) => Some(u.to_string()),
        crate::ast::definitions::ExprUnit::Unitless => Some(String::new()),
        crate::ast::definitions::ExprUnit::Unknown => None,
      };
    }
    // Fallback: simple identifier lookup via symbol_manager
    if let Some(name) = self.find_first_identifier(expr)
      && let Some(manager) = &self.symbol_manager
      && let Ok(Some(symbol)) = manager.lookup_var_symbol(&name)
    {
      // Physical unit may legitimately be None for unitless variables.
      return Some(symbol.physical_unit.clone().unwrap_or_default());
    }
    None
  }

  /// Generate IR for a program, returning Result instead of panicking.
  ///
  /// This is the canonical entry point for IR generation. All code paths
  /// should use this or `try_generate_owned`.
  pub fn try_generate(
    mut self,
    program: &Program,
    symbol_manager: &'a SqliteSymbolManager,
    is_debug: bool,
    checked_overflow: bool,
    test_mode: bool,
    include_stdlib: bool,
  ) -> CompileResult<Module> {
    self.symbol_manager = Some(symbol_manager);
    self.is_debug = is_debug;
    self.checked_overflow = checked_overflow;
    self.test_mode = test_mode;
    // Add standard library extern functions
    if include_stdlib {
      self.builder.add_stdlib_externs();
    }

    // Check if there's any top-level code (non-function definitions)
    let has_top_level = program.statements.iter().any(|stmt| {
      matches!(
        stmt,
        Stmt::VarDef(_)
          | Stmt::Assign(_)
          | Stmt::Grow(_)
          | Stmt::Shrink(_)
          | Stmt::CompoundAssign(_)
          | Stmt::If(_)
          | Stmt::When(_)
          | Stmt::Switch(_)
          | Stmt::Match(_)
          | Stmt::Loop(_)
          | Stmt::Stdout(_)
          | Stmt::Stderr(_)
          | Stmt::Log(_)
          | Stmt::Debug(_)
          | Stmt::FnCall(_)
          | Stmt::IndirectCall(_)
          | Stmt::Return(_)
          | Stmt::ExitProgram(_)
          | Stmt::Stdin(_)
          | Stmt::AddError(_)
          | Stmt::AlertErrors(_)
          | Stmt::Alert(_)
          | Stmt::TestSuite(_)
      )
    });

    // A merged non-root module's synthetic main is renamed to a load-time
    // init function (see `generate_and_merge_module`). The root main runs every
    // one of them, in merge order (dependency order), before its own top-level
    // code: a module-level lexicon global is constructed there and must exist
    // before any module or top-level code reads it.
    let merged_module_inits: Vec<String> = if self.module_qualifier.is_none() {
      self
        .builder
        .module()
        .functions
        .iter()
        .filter(|f| f.name.starts_with(MODULE_INIT_PREFIX))
        .map(|f| f.name.clone())
        .collect()
    } else {
      Vec::new()
    };

    // If there's top-level code (or a merged module needs load-time init), wrap
    // it in a main function (only in "main" mode).
    // (Note: user-defined 'main' functions are rejected by semantic analysis)
    // main returns i32 (0 for success) per C runtime convention
    // In "lib" mode, top-level code is not wrapped in main (library compilation)
    let create_main = (has_top_level || !merged_module_inits.is_empty()) && self.mode == "main";
    if create_main {
      self._start_function("main", IrType::I32, Linkage::Export);
      self.push_scope();
      for init_name in &merged_module_inits {
        // The init function returns i32 per the C runtime convention; the root
        // ignores the status.
        self.builder.call_named(init_name, Vec::new(), IrType::I32);
      }
    }

    // Process all statements in the program. Top-level runtime code and test
    // suites are gated by #mode so both branches stay present in the IR.
    for stmt in &program.statements {
      let in_main = self.builder.get_current_func().is_some();
      if in_main && Self::is_top_level_runtime_stmt(stmt) {
        let merge = self.begin_mode_guard("run");
        self.try_generate_stmt(stmt)?;
        self.end_mode_guard(merge);
      } else if in_main && matches!(stmt, Stmt::TestSuite(_)) {
        let merge = self.begin_mode_guard("test");
        self.try_generate_stmt(stmt)?;
        self.end_mode_guard(merge);
      } else {
        self.try_generate_stmt(stmt)?;
      }
    }

    // Close the main function if we created one.
    // Emit global text and dynamic-array cleanup, then auto-free for locals,
    // before returning. Return 0 (success) per C runtime convention.
    if create_main {
      if !self.builder.is_current_block_terminated() {
        // A merged non-root module's synthetic main becomes its load-time init
        // function. Its globals must outlive module load, so global cleanup is
        // left to the root program-end pass; only local temporaries are freed
        // here.
        if self.module_qualifier.is_none() {
          self.emit_global_text_auto_free();
          self.emit_global_dynamic_array_auto_destroy();
        }
        self.emit_auto_free();
      }
      let zero = self.builder.const_int(IrType::I32, 0);
      self.builder.ret(zero);
      self.pop_scope();
    }

    // Return the completed module
    Ok(self.builder.build())
  }

  /// Load stdlib functions directly into a module (without self mutation)
  /// Generate IR from an OwnedAnalyzer (which owns the symbol manager).
  /// This wraps try_generate to work with the owned variant.
  /// NOTE: This temporarily creates a borrowed analyzer - the owned variant is only used for ownership,
  /// the actual IR generation uses the symbol manager from the owned analyzer.
  pub fn try_generate_owned<'b>(
    mut self,
    program: &Program,
    analyzer: &'b crate::semantic_analysis::OwnedAnalyzer,
    include_stdlib: bool,
  ) -> CompileResult<Module>
  where
    'b: 'a,
  {
    // Use the OwnedAnalyzer's symbol manager for type lookups during IR generation
    // This allows us to resolve array element types and dimensions correctly
    self.symbol_manager = Some(analyzer.symbols());

    // Propagate debug mode from compiler options
    self.is_debug = analyzer.is_debug();

    // Propagate overflow checking from compiler options
    self.checked_overflow = analyzer.checked_overflow();

    // Propagate execution mode from compiler options
    self.test_mode = analyzer.test_mode();

    // Add standard library extern functions
    if include_stdlib {
      self.builder.add_stdlib_externs();
    }

    // Check if there's any top-level code (non-function definitions)
    let has_top_level = program.statements.iter().any(|stmt| {
      matches!(
        stmt,
        Stmt::VarDef(_)
          | Stmt::Assign(_)
          | Stmt::Grow(_)
          | Stmt::Shrink(_)
          | Stmt::CompoundAssign(_)
          | Stmt::If(_)
          | Stmt::When(_)
          | Stmt::Switch(_)
          | Stmt::Match(_)
          | Stmt::Loop(_)
          | Stmt::Stdout(_)
          | Stmt::Stderr(_)
          | Stmt::Log(_)
          | Stmt::Debug(_)
          | Stmt::FnCall(_)
          | Stmt::IndirectCall(_)
          | Stmt::Return(_)
          | Stmt::ExitProgram(_)
          | Stmt::Stdin(_)
          | Stmt::AddError(_)
          | Stmt::AlertErrors(_)
          | Stmt::Alert(_)
          | Stmt::TestSuite(_)
      )
    });

    // A merged non-root module's synthetic main is renamed to a load-time
    // init function (see `generate_and_merge_module`). The root main runs every
    // one of them, in merge order (dependency order), before its own top-level
    // code so module-level lexicons exist before any code reads them.
    let merged_module_inits: Vec<String> = if self.module_qualifier.is_none() {
      self
        .builder
        .module()
        .functions
        .iter()
        .filter(|f| f.name.starts_with(MODULE_INIT_PREFIX))
        .map(|f| f.name.clone())
        .collect()
    } else {
      Vec::new()
    };

    // If there's top-level code (or a merged module needs load-time init), wrap
    // it in a main function (only in "main" mode).
    let create_main = (has_top_level || !merged_module_inits.is_empty()) && self.mode == "main";
    if create_main {
      self._start_function("main", IrType::I32, Linkage::Export);
      self.push_scope();
      for init_name in &merged_module_inits {
        // The init function returns i32 per the C runtime convention; the root
        // ignores the status.
        self.builder.call_named(init_name, Vec::new(), IrType::I32);
      }
    }

    // Process all statements in the program. Top-level runtime code and test
    // suites are gated by #mode so both branches stay present in the IR.
    for stmt in &program.statements {
      let in_main = self.builder.get_current_func().is_some();
      if in_main && Self::is_top_level_runtime_stmt(stmt) {
        let merge = self.begin_mode_guard("run");
        self.try_generate_stmt(stmt)?;
        self.end_mode_guard(merge);
      } else if in_main && matches!(stmt, Stmt::TestSuite(_)) {
        let merge = self.begin_mode_guard("test");
        self.try_generate_stmt(stmt)?;
        self.end_mode_guard(merge);
      } else {
        self.try_generate_stmt(stmt)?;
      }
    }

    // Finalize the main function if it was created.
    // Emit global text and dynamic-array cleanup, then auto-free for locals, before
    // returning. Return 0 (success) per C runtime convention. A merged module's
    // init function skips global cleanup: its globals outlive module load and
    // are released by the root program-end pass.
    if create_main {
      if !self.builder.is_current_block_terminated() {
        if self.module_qualifier.is_none() {
          self.emit_global_text_auto_free();
          self.emit_global_dynamic_array_auto_destroy();
        }
        self.emit_auto_free();
      }
      self.pop_scope();
      let zero_val = self.builder.const_int(IrType::I32, 0);
      self.builder.ret(zero_val);
    }

    Ok(self.builder.build())
  }

  /// Load only builtins.lale (type str, FFI declarations, type conversions)
  /// into the target module. Always runs before user code generation.
  /// Builtins are embedded in the compiler binary — no filesystem dependency.
  pub fn load_builtins_into_module(
    target_module: &mut Module,
    checked_overflow: bool,
  ) -> CompileResult<()> {
    let builtins_source = crate::builtins::BUILTINS_SOURCE;
    let builtins_pairs = crate::LaleParser::parse(crate::Rule::program, builtins_source)
      .map_err(|e| format!("Parse error in embedded builtins.lale: {}", e))?;

    let builtins_program = crate::ast::builder::build_program(builtins_pairs, "builtins.lale")?;

    Self::compile_and_merge_program(
      target_module,
      "builtins",
      builtins_program.statements,
      checked_overflow,
    )
  }

  /// Load the standard library (plus builtins, needed for analysis) into the
  /// target module. Only runs when stdlib is enabled. Builtins functions that
  /// already exist in the target (from `load_builtins_into_module`) are remapped
  /// rather than duplicated.
  pub fn load_stdlib_into_module(
    target_module: &mut Module,
    stdlib: crate::config::StdlibLevel,
    checked_overflow: bool,
  ) -> CompileResult<()> {
    use crate::semantic_analysis::module_resolver::resolve_stdlib_path;

    if stdlib == crate::config::StdlibLevel::None {
      return Ok(());
    }

    let stdlib_dir = resolve_stdlib_path();
    let stdlib_path = match stdlib {
      crate::config::StdlibLevel::None => unreachable!(),
      crate::config::StdlibLevel::Core => stdlib_dir.join("core.lale"),
      crate::config::StdlibLevel::Full => stdlib_dir.join("full.lale"),
    };

    if !stdlib_path.exists() {
      return Ok(());
    }

    // Collect builtins (needed for analysis) + stdlib module statements
    let mut all_statements = Vec::new();

    let builtins_source = crate::builtins::BUILTINS_SOURCE;
    let builtins_pairs = crate::LaleParser::parse(crate::Rule::program, builtins_source)
      .map_err(|e| format!("Parse error in embedded builtins.lale: {}", e))?;
    let builtins_program = crate::ast::builder::build_program(builtins_pairs, "builtins.lale")?;
    all_statements.extend(builtins_program.statements);

    Self::collect_stdlib_modules(stdlib_path.as_path(), &mut all_statements)?;

    Self::compile_and_merge_program(target_module, "stdlib", all_statements, checked_overflow)
  }

  /// Shared pipeline: analyze a program, generate IR, and copy functions +
  /// globals into the target module. Used by both `load_builtins_into_module`
  /// and `load_stdlib_into_module`.
  fn compile_and_merge_program(
    target_module: &mut Module,
    source_name: &str,
    statements: Vec<crate::ast::Stmt>,
    checked_overflow: bool,
  ) -> CompileResult<()> {
    if statements.is_empty() {
      return Ok(());
    }

    let program = crate::ast::Program {
      statements,
      location: crate::ast::SourceLocation {
        source_file: source_name.to_string(),
        line: 1,
        col: 1,
        start_pos: 0,
        end_pos: 0,
      },
      global_symbol_table: Default::default(),
    };

    use crate::semantic_analysis::analyzer::{AnalyzerResults, analyze_ast_with_options};
    let analyzer = analyze_ast_with_options(
      &program,
      crate::config::CompilerOptions::default().checked_overflow(checked_overflow),
    );

    if !analyzer.is_valid() {
      let errors: Vec<String> = analyzer
        .get_errors()
        .iter()
        .map(|e| {
          format!(
            "{}:{}:{}: {}",
            source_name, e.location.line, e.location.col, e.message
          )
        })
        .collect();
      return Err(crate::error::CompileError::Semantic(errors.join("\n")));
    }

    let processed = crate::semantic_analysis::process_ct_directives(&program, &analyzer);

    // Generate IR. Use "main" mode so VarDefs are processed.
    // The synthetic main is filtered out during copy.
    let ir_gen = IrGenerator::new(source_name);
    let src_module = ir_gen.try_generate_owned(&processed, &analyzer, false)?;

    Self::copy_module_to_target(target_module, &src_module);
    Ok(())
  }

  /// Copy functions and Internal globals from source module to target module.
  /// Functions that already exist in the target are remapped (not duplicated).
  /// Internal globals referenced by copied functions are also copied with ID remapping.
  fn copy_module_to_target(target_module: &mut Module, src_module: &Module) {
    use crate::ir::instructions::{FuncRef, Instruction};

    // Copy struct definitions (e.g. `str` from builtins.lale) into the target.
    // Skip structs that already exist by name so a struct is never duplicated.
    for struct_def in &src_module.structs {
      if target_module.struct_def(&struct_def.name).is_none() {
        target_module.add_struct(struct_def.clone());
      }
    }

    // First pass: build function ID remap
    let mut id_remap_map = std::collections::HashMap::new();
    let mut funcs_to_add = Vec::new();

    for func in &src_module.functions {
      if func.name == "main" {
        continue;
      }
      if let Some(existing) = target_module.functions.iter().find(|f| f.name == func.name) {
        id_remap_map.insert(func.id, existing.id);
      } else {
        let new_id = target_module.alloc_func_id();
        id_remap_map.insert(func.id, new_id);
        funcs_to_add.push((func.clone(), new_id));
      }
    }

    // Extern declarations travel with the functions that call them. A contracted
    // extern is always copied because its contract is data that code generation
    // and IR serialisation need; a compiler-emitted hook (for example
    // `__lale_text_scan_bytes`) is copied only when a merged function calls it,
    // so the root module keeps a declaration for every foreign symbol it names.
    // A contract-free extern with no call site stays implicit, which keeps the
    // merged IR in its historical form.
    let mut called_externs: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for (func, _) in &funcs_to_add {
      for block in &func.blocks {
        for instr in &block.instructions {
          if let Instruction::Call {
            func: FuncRef::External(name),
            ..
          }
          | Instruction::CallVoid {
            func: FuncRef::External(name),
            ..
          } = instr
          {
            called_externs.insert(name.as_str());
          }
        }
      }
    }
    for ext in &src_module.extern_funcs {
      let needed = ext.ffi_return.is_some() || called_externs.contains(ext.name.as_str());
      if needed && !target_module.has_extern_func(&ext.name) {
        target_module.add_extern_func(ext.clone());
      }
    }

    // Collect globals (Internal AND Export) referenced by copied functions and
    // add them to the target with ID remapping. Export globals are referenced by
    // functions too (e.g. `export fn get_e() returns u32 { return e }`), so their
    // IDs must be remapped exactly like Internal globals. The constant initializer
    // travels with the global (§5.29), so the value survives the merge.
    let mut global_id_remap_map = std::collections::HashMap::new();
    for (func, _) in &funcs_to_add {
      for block in &func.blocks {
        for instr in &block.instructions {
          if let Instruction::GlobalAddr { global, .. } = instr {
            if global_id_remap_map.contains_key(global) {
              continue;
            }
            let Some(g) = src_module.globals.iter().find(|gl| gl.id == *global) else {
              continue;
            };
            // A global with this name may already exist in the target (e.g.
            // builtins globals shared with the stdlib). Remap to the existing ID.
            if let Some(existing_id) = target_module.global_id(&g.name) {
              global_id_remap_map.insert(*global, existing_id);
              continue;
            }
            let new_id = target_module.add_global(&g.name, g.ty.clone(), g.linkage);
            if let Some(new_g) = target_module.global_mut(new_id) {
              new_g.initializer = g.initializer.clone();
              new_g.unit = g.unit.clone();
            }
            global_id_remap_map.insert(*global, new_id);
          }
        }
      }
    }

    // Second pass: remap and add functions
    for (mut func, new_id) in funcs_to_add {
      func.id = new_id;
      for block in &mut func.blocks {
        for instr in &mut block.instructions {
          Self::remap_funcref_in_instruction(instr, &id_remap_map);
          Self::remap_globaladdr_in_instruction(instr, &global_id_remap_map);
        }
      }
      target_module.register_func(func.name.clone(), new_id);
      target_module.functions.push(func);
    }

    // Third pass: merge Export globals that no copied function referenced, so
    // importing modules can reference them by name. The value travels with the
    // global via its constant initializer (§5.29), so no top-level `Store` needs
    // to be propagated.
    for g in &src_module.globals {
      if g.linkage == Linkage::Export && target_module.global_id(&g.name).is_none() {
        let new_id = target_module.add_global(&g.name, g.ty.clone(), g.linkage);
        if let Some(new_g) = target_module.global_mut(new_id) {
          new_g.initializer = g.initializer.clone();
          new_g.unit = g.unit.clone();
        }
      }
    }
  }

  /// Generate IR for a non-root user module and merge it into `target_module`.
  ///
  /// Unlike `compile_and_merge_program` (which re-analyzes with a fresh symbol
  /// manager), this uses the caller-supplied shared symbol manager, so the
  /// module's cross-module references resolve against the same SQLite database
  /// every module shares. `program` must already have its `#if`/`#end if`
  /// directives resolved.
  pub fn generate_and_merge_module(
    target_module: &mut Module,
    module_name: &str,
    program: &Program,
    symbol_manager: &SqliteSymbolManager,
    is_debug: bool,
    checked_overflow: bool,
    test_mode: bool,
  ) -> CompileResult<()> {
    // Generate against the already-merged module so builtin types (`text`,
    // `binary`), externs (`__lale_malloc_u64`, `write`, …), and previously
    // merged user modules are visible. `copy_module_to_target` below copies only
    // the definitions this module adds; the prelude and earlier modules are
    // skipped by name.
    let mut base = target_module.clone();
    base.name = module_name.to_string();
    // The root adds the stdlib externs when it generates, after the non-root
    // modules; seed them here so a module that allocates or prints compiles.
    // Deduplicate by name because builtins may already declare some hooks.
    let mut hooks = Module::new("__stdlib_externs");
    hooks.add_stdlib_externs();
    for ext in hooks.extern_funcs {
      if !base.has_extern_func(&ext.name) {
        base.add_extern_func(ext);
      }
    }
    let mut ir_gen =
      IrGenerator::with_module_and_stdlib(base, "main", crate::config::StdlibLevel::Full);
    // Qualify this module's globals by its file name so same-named exports across
    // modules stay distinct in the merged IR (`@math.lale.e` vs `@physics.lale.e`).
    ir_gen.set_module_qualifier(module_name);
    let mut src_module = ir_gen.try_generate(
      program,
      symbol_manager,
      is_debug,
      checked_overflow,
      test_mode,
      false, // the prelude already declares the stdlib externs
    )?;
    // Rename the synthetic main into a load-time init function so its
    // module-level construction (notably lexicon global literals) survives the
    // merge and runs from the root main in dependency order.
    if let Some(main_func) = src_module.functions.iter_mut().find(|f| f.name == "main") {
      main_func.name = Self::unique_module_init_name(target_module, module_name);
    }
    Self::copy_module_to_target(target_module, &src_module);
    Ok(())
  }

  /// A unique function name for the load-time initialisation function of a
  /// merged module. Module file names are sanitised and disambiguated so two
  /// modules with the same file name in different directories cannot collide.
  fn unique_module_init_name(target: &Module, module_name: &str) -> String {
    let mut sanitized: String = module_name
      .chars()
      .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
      .collect();
    if sanitized.is_empty() {
      sanitized.push_str("module");
    }
    let mut candidate = format!("{MODULE_INIT_PREFIX}{sanitized}");
    let mut suffix = 2;
    while target.func_id(&candidate).is_some()
      || target.functions.iter().any(|f| f.name == candidate)
    {
      candidate = format!("{MODULE_INIT_PREFIX}{sanitized}_{suffix}");
      suffix += 1;
    }
    candidate
  }

  /// Recursively collect all statements from stdlib modules and their dependencies
  fn collect_stdlib_modules(
    stdlib_path: &std::path::Path,
    all_statements: &mut Vec<crate::ast::Stmt>,
  ) -> CompileResult<()> {
    Self::collect_stdlib_modules_impl(
      stdlib_path,
      all_statements,
      &mut std::collections::HashSet::new(),
    )
  }

  /// Implementation of collect_stdlib_modules with a mutable visited set
  fn collect_stdlib_modules_impl(
    stdlib_path: &std::path::Path,
    all_statements: &mut Vec<crate::ast::Stmt>,
    visited: &mut std::collections::HashSet<std::path::PathBuf>,
  ) -> CompileResult<()> {
    use std::fs;

    // Canonicalize path to avoid duplicates. Fail on filesystem errors.
    let canonical_path = stdlib_path.canonicalize().map_err(|e| {
      format!(
        "Cannot access stdlib path '{}': {}",
        stdlib_path.display(),
        e
      )
    })?;

    // Skip if already visited
    if visited.contains(&canonical_path) {
      return Ok(());
    }
    visited.insert(canonical_path);

    // Read the source
    let stdlib_source =
      fs::read_to_string(stdlib_path).map_err(|e| IrGenError::InvalidBuilderState {
        reason: format!(
          "Failed to read stdlib file {}: {}",
          stdlib_path.display(),
          e
        ),
      })?;

    // Parse the stdlib
    use super::{LaleParser, Rule};
    use pest::Parser;

    let parsed = LaleParser::parse(Rule::program, &stdlib_source).map_err(|e| {
      IrGenError::InvalidBuilderState {
        reason: format!("Failed to parse stdlib {}: {}", stdlib_path.display(), e),
      }
    })?;

    // Build AST from parsed stdlib
    use crate::ast::builder::build_program;
    let stdlib_program =
      build_program(parsed, stdlib_path.to_str().unwrap_or("stdlib")).map_err(|e| {
        IrGenError::InvalidBuilderState {
          reason: format!("Failed to build stdlib AST: {}", e),
        }
      })?;

    // First, recursively collect from dependencies (so they're processed first).
    // `use` statements inside compile-time blocks count: the platform modules
    // are imported under `#if`, and they must be present before conditions are
    // evaluated.
    let mut use_stmts = Vec::new();
    crate::semantic_analysis::module_resolver::collect_use_statements(
      &stdlib_program.statements,
      &mut use_stmts,
    );
    for use_stmt in &use_stmts {
      {
        // Resolve the module path relative to the current file
        let module_name = use_stmt
          .path
          .iter()
          .map(|s| s.node.as_str())
          .collect::<Vec<_>>()
          .join("/");
        let stdlib_dir = stdlib_path.parent().ok_or_else(|| {
          format!(
            "Stdlib path '{}' has no parent directory",
            stdlib_path.display()
          )
        })?;
        let dep_path = stdlib_dir.join(format!("{}.lale", module_name));

        if dep_path.exists() {
          Self::collect_stdlib_modules_impl(&dep_path, all_statements, visited)?;
        }
      }
    }

    // Now add all statements from this module
    all_statements.extend(stdlib_program.statements);

    Ok(())
  }

  /// Load stdlib functions for the interpreter and add them to target module
  pub fn load_and_add_stdlib(&mut self, target_module: &mut Module) -> CompileResult<()> {
    Self::load_stdlib_into_module(target_module, self.stdlib, self.checked_overflow)
  }

  /// Remap FuncRef::Id calls in an instruction using the provided ID mapping.
  /// This is used when merging stdlib functions into the target module to update
  /// internal function call references to use the new IDs.
  fn remap_funcref_in_instruction(
    instr: &mut crate::ir::instructions::Instruction,
    id_remap: &std::collections::HashMap<crate::ir::values::FuncId, crate::ir::values::FuncId>,
  ) {
    use crate::ir::instructions::FuncRef;
    use crate::ir::instructions::Instruction;

    match instr {
      Instruction::Call { func, .. } => {
        if let FuncRef::Id(old_id) = func
          && let Some(&new_id) = id_remap.get(old_id)
        {
          *func = FuncRef::Id(new_id);
        }
      }
      Instruction::CallVoid { func, .. } => {
        if let FuncRef::Id(old_id) = func
          && let Some(&new_id) = id_remap.get(old_id)
        {
          *func = FuncRef::Id(new_id);
        }
      }
      _ => {
        // Other instruction types don't have function references
      }
    }
  }

  /// Remap GlobalAddr instruction global IDs within a single instruction.
  /// This is used when merging stdlib globals into the target module to update
  /// internal global references to use the new IDs.
  fn remap_globaladdr_in_instruction(
    instr: &mut crate::ir::instructions::Instruction,
    id_remap: &std::collections::HashMap<crate::ir::values::GlobalId, crate::ir::values::GlobalId>,
  ) {
    use crate::ir::instructions::Instruction;

    if let Instruction::GlobalAddr { global, .. } = instr
      && let Some(&new_id) = id_remap.get(global)
    {
      *global = new_id;
    }
  }

  /// True when a top-level statement is runtime user code that should execute
  /// only in `run` mode (as opposed to a definition or a test suite).
  fn is_top_level_runtime_stmt(stmt: &Stmt) -> bool {
    matches!(
      stmt,
      Stmt::Assign(_)
        | Stmt::Grow(_)
        | Stmt::Shrink(_)
        | Stmt::CompoundAssign(_)
        | Stmt::ValueAtAssign(_)
        | Stmt::FnCall(_)
        | Stmt::IndirectCall(_)
        | Stmt::If(_)
        | Stmt::When(_)
        | Stmt::Match(_)
        | Stmt::Switch(_)
        | Stmt::Loop(_)
        | Stmt::Stdout(_)
        | Stmt::Stderr(_)
        | Stmt::Log(_)
        | Stmt::Debug(_)
        | Stmt::Stdin(_)
        | Stmt::Assert(_)
        | Stmt::Alert(_)
        | Stmt::AddError(_)
        | Stmt::AlertErrors(_)
        | Stmt::ExitProgram(_)
    )
  }

  /// Emit a runtime guard `#mode == mode` and position inside its body block.
  /// Returns the merge block to jump to after the guarded statements.
  ///
  /// Both branches stay present in the IR: the comparison is against a
  /// compile-time constant, so the interpreter evaluates it and a future AOT
  /// optimizer dead-code-eliminates the untaken branch.
  fn begin_mode_guard(&mut self, mode: &str) -> BlockId {
    let mode_const = self
      .builder
      .const_string(if self.test_mode { "test" } else { "run" });
    let expected = self.builder.const_string(mode);
    let cond = self.builder.eq(mode_const, expected);

    let body_block = self.builder.create_block("mode.body");
    let merge_block = self.builder.create_block("mode.merge");
    self.builder.cond_br(cond, body_block, merge_block);
    self.builder.position_at(body_block);
    merge_block
  }

  /// Branch to the merge block (if not already terminated) and continue there.
  fn end_mode_guard(&mut self, merge_block: BlockId) {
    if !self.builder.is_current_block_terminated() {
      self.builder.br(merge_block);
    }
    self.builder.position_at(merge_block);
  }

  /// Dispatch a statement to the appropriate generator method.
  ///
  /// Every statement is wrapped in a temporary-ownership frame: values an
  /// expression produces but does not store are released when the statement
  /// ends (LDP-0003 §3.1.2, "Freeing the received value"). The wrapper records
  /// the frame and releases anything still live after the statement's code has
  /// been generated.
  fn try_generate_stmt(&mut self, stmt: &Stmt) -> CompileResult<()> {
    let frame = (
      self.statement_temporaries.len(),
      self.builder.get_current_block(),
    );
    self.statement_temp_frames.push(frame);
    let result = self.generate_stmt_inner(stmt);
    self.statement_temp_frames.pop();
    self.release_statement_temporaries(frame.0);
    result
  }

  /// Release a value that owns heap data and that no variable or container took
  /// ownership of. A dynamic array's descriptor value is materialised in a slot
  /// before its destructor runs, because the destructor takes an address.
  fn release_owned_temp(&mut self, value: ValueId, ty: IrType) {
    if let IrType::DynamicArray { .. } = &ty {
      let descriptor = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
        value
      } else {
        let slot = self.builder.alloca(ty.clone());
        self.builder.store(value, slot);
        slot
      };
      self.emit_dynamic_array_destroy(descriptor, ty);
    } else if matches!(&ty, IrType::Lexicon { .. }) {
      // The lexicon destructor releases the entry and index buffers through a
      // descriptor slot, so a register descriptor is materialised first.
      let descriptor = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
        value
      } else {
        let slot = self.builder.alloca(ty.clone());
        self.builder.store(value, slot);
        slot
      };
      self.builder.destroy(descriptor, ty);
    } else if let IrType::Optional(inner) = &ty
      && matches!(inner.as_ref(), IrType::DynamicArray { .. })
    {
      // An owned optional array temporary: release the payload when present.
      let inner = (**inner).clone();
      let slot = self.builder.alloca(ty.clone());
      self.builder.store(value, slot);
      self.emit_optional_dynamic_array_destroy(slot, &inner);
    } else if let IrType::Struct { name } = &ty
      && self.enum_variants.contains_key(name)
      && matches!(self.get_value_type(value), IrType::Ptr(_))
    {
      // An owning enum spill slot (a `switch` rvalue scrutinee): load the final
      // image as its active variant and destroy it with its field types.
      let loaded = self.builder.load(value, ty.clone());
      self.builder.destroy(loaded, ty);
    } else {
      self.builder.destroy(value, ty);
    }
  }

  /// Register a freshly produced value as owned by the current statement. It is
  /// released at the end of that statement unless a move site claims it.
  ///
  /// Registration is limited to values defined in the statement's entry block:
  /// a value created inside a conditional branch may never execute while the
  /// statement's continuation still runs, so releasing it there would name an
  /// undefined value. Values created in nested statements are registered and
  /// released by those nested statements.
  fn register_owned_temp(&mut self, value: ValueId) {
    let Some(&(_, entry_block)) = self.statement_temp_frames.last() else {
      return;
    };
    if self.builder.get_current_block() != entry_block {
      return;
    }
    let ty = self.get_value_type(value);
    // A `text` / `binary` call result is already released by the consumer that
    // handles it (output, interpolation, binding), so registering it here would
    // free it twice. An internal copy of a field or element is registered
    // explicitly through `register_owned_temp_as` instead.
    if matches!(&ty, IrType::Struct { name } if name == "text" || name == "binary") {
      return;
    }
    self.register_owned_temp_as(value, ty);
  }

  /// Register a value produced by the generator itself, whose definition is on
  /// the statement's code path by construction (a descriptor slot built by an
  /// introspection query, a deep copy on the current path).
  fn register_owned_temp_as(&mut self, value: ValueId, ty: IrType) {
    if !self.type_owns_heap_data(&ty) {
      return;
    }
    // Register the value for failure-path cleanup: if operand evaluation aborts
    // before the statement-end destroy runs, the interpreter releases it during
    // unwinding (LDP-0005 criterion 49).
    self.builder.cleanup_register(value, ty.clone());
    self.statement_temporaries.push((value, ty));
  }

  /// Claim a registered temporary: the caller moves the value into storage, so
  /// the end-of-statement release must skip it. Returns whether it was
  /// registered.
  fn take_statement_temp(&mut self, value: ValueId) -> bool {
    match self
      .statement_temporaries
      .iter()
      .position(|(registered, _)| *registered == value)
    {
      Some(position) => {
        self.statement_temporaries.remove(position);
        // The caller takes ownership, so failure-path cleanup must not release
        // it any more (LDP-0005 criterion 49).
        self.builder.cleanup_release(value);
        true
      }
      None => false,
    }
  }

  /// Whether a value is currently registered as a statement temporary.
  fn is_statement_temp(&self, value: ValueId) -> bool {
    self
      .statement_temporaries
      .iter()
      .any(|(registered, _)| *registered == value)
  }

  /// Release every temporary registered after `watermark`. Removing the entries
  /// first means a later (outer) drain never releases them a second time.
  fn release_statement_temporaries(&mut self, watermark: usize) {
    if self.statement_temporaries.len() <= watermark {
      return;
    }
    let temporaries = self.statement_temporaries.split_off(watermark);
    if self.builder.is_current_block_terminated() {
      return;
    }
    for (value, ty) in temporaries {
      self.builder.cleanup_release(value);
      self.release_owned_temp(value, ty);
    }
  }

  /// Dispatch a statement to the appropriate generator method.
  ///
  /// This is the entry point for all IR code generation from statements.
  /// Each statement type (var def, assignment, if, loop, fn call, etc.)
  /// has its own `try_generate_*` method. The dispatcher delegates and
  /// propagates errors via `CompileResult<()>`.
  fn generate_stmt_inner(&mut self, stmt: &Stmt) -> CompileResult<()> {
    match stmt {
      Stmt::Use(_) => {
        // Use statements are compile-time only; no IR generation needed
      }
      Stmt::TypeDef(type_def) => {
        // Generate constructor function for the type
        self.generate_type_constructor(type_def);
      }
      Stmt::EnumDef(enum_def) => {
        // Generate constructor functions for each enum variant
        self.generate_enum_constructors(enum_def);
      }
      Stmt::Switch(switch_stmt) => {
        self.generate_switch(switch_stmt);
      }
      Stmt::Match(match_stmt) => {
        // In lib mode, skip top-level match statements (require main context)
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_match(match_stmt);
        }
      }
      Stmt::VarDef(var_def) => {
        // In lib mode, skip top-level defs (they would require a main function context)
        // Function-level defs are handled normally
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.try_generate_var_def(var_def)?;
        }
      }
      Stmt::UnsafeDecl(decl) => {
        self.try_generate_unsafe_decl(decl)?;
      }
      Stmt::Assign(assign) => {
        // In lib mode, skip top-level statements (require main function context)
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.try_generate_assign(assign)?;
        }
      }
      Stmt::LexiconAssign(assign) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.try_generate_lexicon_assign(assign)?;
        }
      }
      Stmt::LexiconRemove(remove) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.try_generate_lexicon_remove(remove)?;
        }
      }
      Stmt::Grow(grow) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.try_generate_grow(grow)?;
        }
      }
      Stmt::Shrink(shrink) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.try_generate_shrink(shrink)?;
        }
      }
      Stmt::CompoundAssign(compound) => {
        // In lib mode, skip top-level statements (require main function context)
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.try_generate_compound_assign(compound)?;
        }
      }
      Stmt::ValueAtAssign(value_at) => {
        // In lib mode, skip top-level statements (require main function context)
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.try_generate_value_at_assign(value_at)?;
        }
      }
      Stmt::FnDef(fn_def) => self.try_generate_fn_def(fn_def)?,
      Stmt::FnSignature(fn_signature) => self.try_generate_fn_signature(fn_signature)?,
      Stmt::FnCall(fn_call) => {
        // In lib mode, skip top-level function calls (require main context)
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          let result = self.generate_fn_call_expr(fn_call, None);
          // An unused call result is an rvalue released at the end of its
          // statement (LDP-0003 §3.1.2).
          self.register_owned_temp(result);
        }
      }
      Stmt::IndirectCall(call) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          let result = self.generate_indirect_call_expr(call, None);
          self.register_owned_temp(result);
        }
      }
      Stmt::If(if_stmt) => {
        // In lib mode, skip top-level if statements
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_if(if_stmt);
        }
      }
      Stmt::When(when_stmt) => {
        // In lib mode, skip top-level when statements
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_when(when_stmt);
        }
      }
      Stmt::MoveOn(_) => {
        // Intentional no-op: generate nothing
      }
      Stmt::MissingCode(missing) => {
        // In debug mode, emit a runtime warning
        if self.is_debug && (self.builder.get_current_func().is_some() || self.mode == "main") {
          self.generate_missing_code_warning(missing);
        }
        // In release mode: semantic analysis should have already rejected this.
        // If it somehow reaches IR gen, we silently skip it.
      }
      Stmt::Release(release) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_release(release)?;
        }
      }
      Stmt::OnExit(on_exit) => {
        // Collect on_exit statements — they'll be emitted at function exit points.
        self.on_exit_stmts.push((*on_exit.body).clone());
      }
      Stmt::Loop(loop_stmt) => {
        // In lib mode, skip top-level loops
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_loop(loop_stmt);
        }
      }
      Stmt::Return(ret) => {
        // Return statements should only appear in functions
        if self.builder.get_current_func().is_some() {
          self.generate_return(ret);
        }
      }
      Stmt::ExitProgram(exit) => {
        // In lib mode, skip top-level exit statements
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_exit_program(exit);
        }
      }
      Stmt::ExitLoop(_) => {
        // Branch to the current loop's exit block (must be in loop)
        if let Some(&loop_exit) = self.loop_stack.last() {
          self.builder.br(loop_exit);
        }
      }
      Stmt::Rewind(_) => {
        // Rewind (continue to loop header): branch to innermost loop header
        if let Some(&loop_header) = self.loop_header_stack.last() {
          self.builder.br(loop_header);
        }
        // If rewind outside loop, silently do nothing (semantic analysis validates this)
      }
      Stmt::Stdout(write) => {
        // In lib mode, skip top-level write statements
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_stdout(write);
        }
      }
      Stmt::Stderr(warn) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_stderr(warn);
        }
      }
      Stmt::Log(log) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_log(log);
        }
      }
      Stmt::Debug(debug) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_debug(debug);
        }
      }
      Stmt::Stdin(stdin) => {
        self.generate_stdin(stdin)?;
      }
      Stmt::CtIf(ct_if) => {
        return Err(
          IrGenError::InvalidBuilderState {
            reason: format!(
              "compile-time #if at {}:{} reached IR generation; platform conditionals are only \
             supported at module scope",
              ct_if.location.line, ct_if.location.col
            ),
          }
          .into(),
        );
      }
      Stmt::CtFail(_) | Stmt::CtWarn(_) => {
        // Compile-time fail/warn statements are handled during semantic analysis
      }
      Stmt::CtWhen(ct_when) => {
        return Err(
          IrGenError::InvalidBuilderState {
            reason: format!(
              "compile-time #when at {}:{} reached IR generation; platform conditionals are only \
             supported at module scope",
              ct_when.location.line, ct_when.location.col
            ),
          }
          .into(),
        );
      }
      Stmt::CtMatch(ct_match) => {
        return Err(
          IrGenError::InvalidBuilderState {
            reason: format!(
              "compile-time #match at {}:{} reached IR generation; platform conditionals are only \
             supported at module scope",
              ct_match.location.line, ct_match.location.col
            ),
          }
          .into(),
        );
      }
      Stmt::CtSwitch(ct_switch) => {
        return Err(
          IrGenError::InvalidBuilderState {
            reason: format!(
              "compile-time #switch at {}:{} reached IR generation; platform conditionals are only \
             supported at module scope",
              ct_switch.location.line, ct_switch.location.col
            ),
          }
          .into(),
        );
      }
      Stmt::Doc(_) | Stmt::Comment(_) => {
        // Comments don't generate code
      }
      Stmt::AddError(add_error) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_add_error(add_error);
        }
      }
      Stmt::AlertErrors(_) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_drain_errors_alert();
        }
      }
      Stmt::Assert(assert) => {
        self.generate_assert(assert);
      }
      Stmt::Alert(alert) => {
        if self.builder.get_current_func().is_some() || self.mode == "main" {
          self.generate_alert(alert);
        }
      }
      Stmt::TestSuite(suite) => {
        // Generate suite-level declarations (vars/functions) first, then the
        // test cases. Suite vars become mangled globals shared by every case and
        // reachable from suite functions; suite functions become mangled
        // functions callable from cases. Both are invisible to non-test code
        // because they are generated inside the `#mode == "test"` guard emitted
        // by the top-level loop.
        let was_suite_scope_name = self.suite_scope_name.clone();
        let suite_prefix = format!("{}::", suite.name);
        self.suite_scope_name = Some(suite_prefix.clone());
        self.push_scope(); // suite scope: suite vars keyed by simple name

        for decl in suite.declarations() {
          match decl {
            Stmt::VarDef(var_def) => {
              // Force a global so the value is shared across cases and reachable
              // from suite functions; `suite_scope_name` makes `define_var` key
              // it by its simple name in the suite scope.
              let was_in_user_function = self.in_user_function;
              self.in_user_function = false;
              self.try_generate_var_def(var_def)?;
              self.in_user_function = was_in_user_function;
            }
            Stmt::FnDef(fn_def) => {
              let mut mangled = fn_def.clone();
              mangled.name.node = format!("{}{}", suite_prefix, fn_def.name.node);
              self.try_generate_fn_def(&mangled)?;
            }
            _ => ice!(
              "unexpected suite-level declaration in test suite '{}': {:?}",
              suite.name,
              decl
            ),
          }
        }

        for case in suite.cases() {
          // `lale test --filter`: skip cases that don't match any pattern.
          if !test_case_matches(&suite.name, &case.name, &self.test_filter) {
            continue;
          }
          self.builder.test_begin(&suite.name, &case.name);
          let was_in_test_case = self.in_test_case;
          let was_in_user_function = self.in_user_function;
          self.in_test_case = true;
          self.in_user_function = true;
          self.push_scope();
          for stmt in &case.body {
            self.try_generate_stmt(stmt)?;
          }
          // Free the case's string data and dynamic-array payloads before
          // leaving the case scope so that same-named variables in different
          // cases are each cleaned up.
          self.emit_text_data_auto_free();
          self.emit_dynamic_array_auto_destroy();
          self.pop_scope();
          self.in_user_function = was_in_user_function;
          self.in_test_case = was_in_test_case;
          self.builder.test_end();
        }

        self.pop_scope(); // suite scope
        self.suite_scope_name = was_suite_scope_name;
      }
    }
    Ok(())
  }

  /// Generate IR for a variable definition (`var x as T = expr`).
  ///
  /// Strategy:
  /// 1. Generate the initializer expression into an SSA value.
  /// 2. If the variable has a declared type, optionally insert a type
  ///    conversion if the initializer type differs (widening conversions only).
  /// 3. Allocate stack space (for locals) or a global (for globals) and store
  ///    the value.
  ///
  /// The IR type semantic analysis recorded for a variable, if any.
  fn lookup_var_ir_type_from_symbols(&self, name: &str) -> Option<IrType> {
    let manager = self.symbol_manager?;
    let symbol = self.lookup_symbol_any_scope(manager, name)?;
    if symbol.data_type.trim().is_empty() {
      return None;
    }
    Some(self.type_string_to_ir_type(&symbol.data_type))
  }

  /// The descriptor-slot address a lexicon instruction operates on.
  ///
  /// A stored lexicon expression already evaluates to its slot pointer, while
  /// an rvalue descriptor (a literal or call result) is spilled into a fresh
  /// stack slot. The slot does not own the buffers: the descriptor's owner and
  /// its statement-temporary entry still govern their lifetime.
  fn lexicon_container_pointer(&mut self, value: ValueId, lex_type: &IrType) -> ValueId {
    if matches!(
      self.get_value_type(value),
      IrType::Ptr(_) | IrType::Reference { .. }
    ) {
      // A pointer or a reference-to-lexicon is already a descriptor-slot
      // address: the reference value points at the origin descriptor and must
      // never be spilled into a lexicon slot.
      value
    } else {
      let slot = self.builder.alloca(lex_type.clone());
      self.builder.store(value, slot);
      slot
    }
  }

  /// Evaluate a lexicon expression as a descriptor-slot pointer, returning
  /// the slot and its value type.
  fn generate_lexicon_receiver(
    &mut self,
    expr: &Expr,
    fallback_value_ty: Option<&IrType>,
  ) -> CompileResult<(ValueId, IrType)> {
    let expr_type = self.lookup_expr_type(expr);
    let value_ty =
      match reference_lexicon_type_parts(&expr_type).or_else(|| lexicon_type_parts(&expr_type)) {
        Some((_key, value)) => self.type_string_to_ir_type(value),
        None => match fallback_value_ty {
          Some(ty) => ty.clone(),
          None => {
            return Err(CompileError::Generic(format!(
              "a lexicon operation requires a lexicon receiver, got '{expr_type}' (LDP-0005 §2)"
            )));
          }
        },
      };
    let lex_type = IrType::text_lexicon(value_ty.clone());
    let value = self.try_generate_expr_with_resolved_type(expr, Some(&lex_type))?;
    let container = self.lexicon_container_pointer(value, &lex_type);
    Ok((container, value_ty))
  }

  /// Evaluate a lexicon read/membership receiver with object-capture (§2.2.1,
  /// criterion 10).
  ///
  /// A stored receiver is snapshotted (deep copy) before the key runs when the
  /// key expression contains a function call: a call is the only way the
  /// receiver variable, field, or element can be reassigned or released between
  /// receiver evaluation and the lookup, and copy-on-capture is a permitted
  /// liveness mechanism for reads and membership. The snapshot is returned for
  /// the caller to destroy after the instruction.
  fn generate_lexicon_read_receiver(
    &mut self,
    expr: &Expr,
    key_expr: &Expr,
    fallback_value_ty: Option<&IrType>,
  ) -> CompileResult<(ValueId, IrType, Option<LexiconReadSnapshot>)> {
    let (container, value_ty) = self.generate_lexicon_receiver(expr, fallback_value_ty)?;
    // A stored receiver is owned by storage; a reference receiver designates
    // the origin descriptor slot. Either way a call while evaluating the key
    // must not change what the read observes, so capture a snapshot first.
    let reference_receiver = matches!(self.get_value_type(container), IrType::Reference { .. });
    if (!self.expr_reads_stored_owning_value(expr) && !reference_receiver)
      || !Self::expr_contains_call(key_expr)
    {
      return Ok((container, value_ty, None));
    }
    let lex_type = IrType::text_lexicon(value_ty.clone());
    let copied = self.builder.lexicon_copy(container, value_ty.clone());
    // Register the snapshot for failure-path cleanup: a key-evaluation trap or
    // error must release the captured copy (LDP-0005 criterion 49).
    self.builder.cleanup_register(copied, lex_type.clone());
    let slot = self.builder.alloca(lex_type);
    self.builder.store(copied, slot);
    Ok((
      slot,
      value_ty,
      Some(LexiconReadSnapshot { slot, copy: copied }),
    ))
  }

  /// True when evaluating `expr` may call a function, so it may reassign or
  /// release a stored receiver while a read or membership operation is in
  /// progress.
  fn expr_contains_call(expr: &Expr) -> bool {
    match expr {
      Expr::FnCallExpr(_) => true,
      Expr::Binary(bin) => {
        Self::expr_contains_call(&bin.left) || Self::expr_contains_call(&bin.right)
      }
      Expr::Unary(un) => Self::expr_contains_call(&un.operand),
      Expr::Conversion(conv) => Self::expr_contains_call(&conv.operand),
      Expr::Grouped(inner)
      | Expr::Exists(inner)
      | Expr::HasValue(inner)
      | Expr::HasNoValue(inner)
      | Expr::TryPropagate(inner) => Self::expr_contains_call(inner),
      Expr::ArrayIndex(idx) => {
        Self::expr_contains_call(&idx.array) || idx.indices.iter().any(Self::expr_contains_call)
      }
      Expr::MemberAccess(ma) => Self::expr_contains_call(&ma.object),
      Expr::StringLiteral(lit) => lit.parts.iter().any(|part| match part {
        crate::ast::definitions::StringPart::EmbeddedValue(inner) => {
          Self::expr_contains_call(inner)
        }
        crate::ast::definitions::StringPart::Text(_) => false,
      }),
      Expr::BinaryLiteral(_) => false,
      Expr::ArrayLiteral(lit) => {
        lit.elements.iter().any(Self::expr_contains_call)
          || lit.fill.as_deref().is_some_and(Self::expr_contains_call)
          || lit
            .fill_count
            .as_deref()
            .is_some_and(Self::expr_contains_call)
      }
      Expr::LexiconLiteral(lit) => lit.entries.iter().any(|entry| {
        Self::expr_contains_call(&entry.key) || Self::expr_contains_call(&entry.value)
      }),
      Expr::KeyIn(key_in) => {
        Self::expr_contains_call(&key_in.container) || Self::expr_contains_call(&key_in.key)
      }
      Expr::Allocate(alloc) => Self::expr_contains_call(&alloc.size),
      _ => false,
    }
  }

  /// Initialise `slot` with an empty lexicon and insert every literal entry in
  /// source order (LDP-0005 §2.1, §3.3). The interpolation of the entries is
  /// observable through duplicate keys, which semantic analysis has already
  /// rejected when resolvable.
  fn initialize_lexicon_literal(
    &mut self,
    slot: ValueId,
    value_ty: &IrType,
    literal: &LexiconLiteral,
  ) -> CompileResult<()> {
    let descriptor = self.builder.lexicon_init(value_ty.clone());
    self.builder.store(descriptor, slot);
    for entry in &literal.entries {
      let key =
        self.try_generate_expr_with_resolved_type(&entry.key, Some(&IrType::struct_ref("text")))?;
      // Register the key temporary before the value runs: a value-evaluation
      // failure must release it (LDP-0005 criterion 49).
      self.register_lexicon_text_temporary(&entry.key, key, &IrType::struct_ref("text"));
      let value = self.generate_lexicon_value(&entry.value, value_ty)?;
      // `lexset` copies the key and value into the entry buffer, so the
      // key/value expression temporaries stay on the statement-temporary list.
      // A failed entry aborts the whole construction after releasing the
      // partially built lexicon, so no partially initialised literal becomes
      // observable (LDP-0005 §2.2, criterion 21).
      let ok = self.builder.lexicon_set(slot, key, value, value_ty.clone());
      let failed = self.builder.not(ok);
      let fail_block = self.builder.create_block("lexicon.literal.fail");
      let continue_block = self.builder.create_block("lexicon.literal.continue");
      self.builder.cond_br(failed, fail_block, continue_block);
      self.builder.position_at(fail_block);
      self
        .builder
        .destroy(slot, IrType::text_lexicon(value_ty.clone()));
      self.builder.fail_unless(
        ok,
        "lexicon literal construction failed: allocation failed",
        literal.location.source_file.as_str(),
        literal.location.line as i64,
        literal.location.col as i64,
      );
      self.builder.br(continue_block);
      self.builder.position_at(continue_block);
    }
    Ok(())
  }

  /// Evaluate a value expression for a lexicon entry of type `value_ty`.
  ///
  /// A non-optional expression stored in an optional value type is wrapped
  /// with `build_optional_wrap`, and `nothing` is built as the absent optional
  /// (mirroring the binding rule in `try_generate_var_def`).
  fn generate_lexicon_value(&mut self, expr: &Expr, value_ty: &IrType) -> CompileResult<ValueId> {
    let IrType::Optional(inner) = value_ty else {
      let value = self.try_generate_expr_with_resolved_type(expr, Some(value_ty))?;
      let value = self.materialize_lexicon_entry_value(value, value_ty);
      self.register_lexicon_text_temporary(expr, value, value_ty);
      return Ok(value);
    };
    if Self::is_nothing_expression(expr) {
      return self.try_generate_expr_with_resolved_type(expr, Some(value_ty));
    }
    let value = self.try_generate_expr_with_resolved_type(expr, Some(inner))?;
    let value = self.materialize_lexicon_entry_value(value, inner);
    let value_ty_actual = self.get_value_type(value);
    if matches!(value_ty_actual, IrType::Optional(_))
      || Self::is_optional_struct_type(&value_ty_actual)
    {
      Ok(value)
    } else {
      self.register_lexicon_text_temporary(expr, value, inner);
      Ok(self.build_optional_wrap(value, inner))
    }
  }

  /// A dynamic-array expression evaluates to the address of its descriptor
  /// storage (a variable or parameter of array type), while a lexicon entry
  /// stores the descriptor value itself. Load the descriptor words before an
  /// entry copy consumes the value (LDP-0005 §3.7).
  fn materialize_lexicon_entry_value(&mut self, value: ValueId, ty: &IrType) -> ValueId {
    if matches!(ty, IrType::DynamicArray { .. })
      && matches!(self.get_value_type(value), IrType::Ptr(_))
    {
      self.builder.load(value, ty.clone())
    } else {
      value
    }
  }

  /// Register an expression result as a statement temporary when a lexicon
  /// instruction copies it into an entry.
  ///
  /// `register_owned_temp` skips text/binary results because output and
  /// interpolation consume them; `lexset`, `lexget`, `lexexists`, and
  /// `lexremove` copy the bytes/aggregate, so every fresh owning allocation
  /// (`tick_key()`, a concatenation, a constructor result whose field owns
  /// text or an array) must be released at statement end. A stored place (a
  /// variable, a field, an array element) keeps its owner.
  fn register_lexicon_text_temporary(&mut self, expr: &Expr, value: ValueId, ty: &IrType) {
    if !self.type_owns_heap_data(ty) || self.is_statement_temp(value) {
      return;
    }
    if self.expr_reads_stored_owning_value(expr) || self.expr_borrows_dynamic_array_element(expr) {
      return;
    }
    self.register_owned_temp_as(value, ty.clone());
  }

  /// Address of a mutable lexicon receiver for `k in lex = v` and
  /// `remove k from lex` (LDP-0005 §2.2.1, LDP-0013 §3.1.4).
  ///
  /// A receiver targeting a lexicon storage slot yields that descriptor-slot
  /// address. A reference-typed receiver variable, field, or element yields the
  /// origin descriptor-slot pointer directly: no descriptor is copied and no
  /// origin is destroyed here.
  fn generate_lexicon_mutation_target(&mut self, expr: &Expr) -> CompileResult<(ValueId, IrType)> {
    let (slot_address, slot_type) = self.storage_slot_address(expr)?;
    match slot_type {
      IrType::Lexicon { value, .. } => Ok((slot_address, (*value).clone())),
      IrType::Reference { target } => match *target {
        IrType::Lexicon { key, value } => {
          let reference_type = IrType::Reference {
            target: Box::new(IrType::Lexicon {
              key,
              value: value.clone(),
            }),
          };
          let reference = self.builder.load(slot_address, reference_type);
          Ok((reference, *value))
        }
        other => Err(CompileError::Generic(format!(
          "lexicon mutation receiver reference targets '{other}', not a lexicon"
        ))),
      },
      other => Err(CompileError::Generic(format!(
        "lexicon mutation receiver has type '{other}', not a lexicon"
      ))),
    }
  }

  /// `key in lex = value` (LDP-0005 §2.2.1): receiver, key, then value; the
  /// `LexiconSet` instruction copies the key and value into the entry buffer.
  fn try_generate_lexicon_assign(&mut self, assign: &LexiconAssignStmt) -> CompileResult<()> {
    let (container, value_ty) = self.generate_lexicon_mutation_target(&assign.container)?;
    let key =
      self.try_generate_expr_with_resolved_type(&assign.key, Some(&IrType::struct_ref("text")))?;
    // Register the key temporary before the value expression runs, so a failure
    // while evaluating the value releases it (LDP-0005 criterion 49).
    self.register_lexicon_text_temporary(&assign.key, key, &IrType::struct_ref("text"));
    let value = self.generate_lexicon_value(&assign.value, &value_ty)?;
    self.builder.lexicon_set(container, key, value, value_ty);
    Ok(())
  }

  /// `remove key from lex` (LDP-0005 §2.2.1).
  fn try_generate_lexicon_remove(&mut self, remove: &LexiconRemoveStmt) -> CompileResult<()> {
    let (container, value_ty) = self.generate_lexicon_mutation_target(&remove.container)?;
    let key =
      self.try_generate_expr_with_resolved_type(&remove.key, Some(&IrType::struct_ref("text")))?;
    self.register_lexicon_text_temporary(&remove.key, key, &IrType::struct_ref("text"));
    self.builder.lexicon_remove(container, key, value_ty);
    Ok(())
  }

  /// Global vs local detection: a definition at module scope (outside any user
  /// function) becomes an IR global; otherwise it is a stack slot in the
  /// synthetic main or the function's frame.
  fn try_generate_var_def(&mut self, var_def: &VarDefStmt) -> CompileResult<()> {
    let var_name = var_def.name.node.clone();

    // A declaration with no initialiser states its whole value as a shape: a
    // zero-product array with constant extents (LDP-0003 §2.1.11). Semantic
    // analysis rejected every other valueless form, so the remaining cases are
    // exactly the ones below.
    let Some(value_expr) = var_def.value.as_ref() else {
      return self.generate_shape_only_var_def(var_def);
    };

    // A declaration inside a loop body is re-executed on every pass, so it is a
    // frame local even at the top level (mirrors the analyzer's per-iteration
    // rule). The synthetic `loop var` counter is likewise frame-local.
    let is_global = self.is_module_level_definition(var_def.is_loop_var);

    // Count-never-changes stack lowering (LDP-0003 §6.1.3): a function-local
    // array with a provably constant positive count whose payload cannot escape
    // the frame keeps its elements in a fixed frame slot. A `.dimensions`
    // binding has no literal to build in place, so it is generated here; a
    // literal is handled in the array branch below.
    if !is_global && !self.is_sibling_join(&var_name) {
      let candidate = match &var_def.type_annotation {
        Some(annotation) => Some(self.type_name_to_ir_type(annotation)),
        None if self.is_dimensions_expr(value_expr) => Some(IrType::dynamic_array(IrType::U64, 1)),
        None => None,
      };
      if let Some(ty) = candidate
        && let Some((StackArrayPlan::Dimensions, count)) =
          self.stack_lowering_plan(&var_name, &ty, value_expr)
      {
        return self.generate_stack_lowered_dimensions_var(var_def, &ty, count, value_expr);
      }
    }

    // A module-level initialiser is a compile-time constant (LDP-0003 §2.1.6),
    // so fold it **before** generating the value. Generating the constructor
    // first would emit its allocation instructions and run them at module load
    // even when the static initialiser later supersedes the result. Only a type
    // that owns heap data needs this: a scalar keeps its runtime computation, so
    // a float overflow still traps instead of folding to `Infinity`.
    if is_global
      && !self.is_sibling_join(&var_name)
      && let Some(type_annotation) = &var_def.type_annotation
    {
      let ir_type = self.type_name_to_ir_type(type_annotation);
      if self.type_owns_heap_data(&ir_type)
        && let Some(constant) = self.element_constant(value_expr, &ir_type)
      {
        let linkage = if var_def.is_export {
          Linkage::Export
        } else {
          Linkage::Internal
        };
        let storage_name = self.global_storage_name(&var_name);
        let gid = self
          .builder
          .add_global(&storage_name, ir_type.clone(), linkage);
        let ptr = self.builder.global_addr(gid);
        self.builder.set_global_init(gid, constant);
        self.define_var(var_name, ptr, ir_type, Some(gid));
        return Ok(());
      }
    }

    // Determine type: use annotation if present, else infer from expression value.
    // When no annotation exists, we generate the expression first to extract its IR type,
    // then allocate at that type. This avoids the brittle default-I64 fallback.
    let (mut ir_type, pre_generated_value) = if let Some(type_annotation) = &var_def.type_annotation
    {
      let ty = self.type_name_to_ir_type(type_annotation);
      // Array literals (including `[fill with ...]`) are initialized element by
      // element directly into their destination slot below. Generating a temporary
      // here would allocate a second copy of every `str` element that is never
      // freed, so skip it and let `initialize_array_from_literal` do the work.
      // Dynamic arrays follow the same rule through
      // `initialize_dynamic_array_from_literal`.
      if Self::is_array_literal_target(&ty) && matches!(value_expr, Expr::ArrayLiteral(_)) {
        (ty, None)
      } else if matches!(ty, IrType::Lexicon { .. })
        && (matches!(value_expr, Expr::LexiconLiteral(_))
          || Self::expr_is_lexicon_place(value_expr))
      {
        // A lexicon literal is built directly in its destination slot, like an
        // array literal, so no temporary copy is created and freed. A stored
        // source (`var c = t`) is copied from its slot below; generating it
        // here would evaluate it twice.
        (ty, None)
      } else if matches!(ty, IrType::DynamicArray { .. })
        && let Expr::Identifier(id) = value_expr
        && is_global
        && self.array_global_constant(id.name(), &ty).is_some()
      {
        // A module-level seed copy folds into the destination global below;
        // generating a temporary would deep-copy it at module load (LDP-0003
        // §2.1.6).
        (ty, None)
      } else {
        let val = self.try_generate_expr_with_resolved_type(value_expr, Some(&ty))?;
        (ty, Some(val))
      }
    } else if let Some(lex_ty @ IrType::Lexicon { .. }) =
      self.lookup_var_ir_type_from_symbols(&var_name)
    {
      // Semantic analysis inferred a lexicon type for the binding; use it so a
      // literal is built in context and an identifier source is copied.
      if matches!(value_expr, Expr::LexiconLiteral(_)) || Self::expr_is_lexicon_place(value_expr) {
        (lex_ty, None)
      } else {
        let val = self.try_generate_expr_with_resolved_type(value_expr, Some(&lex_ty))?;
        (lex_ty, Some(val))
      }
    } else {
      // No type annotation: generate expression without context to determine its IR type.
      // This works for self-typing expressions (string literals, type constructors,
      // function calls). Unannotated numeric literals are rejected by semantic analysis.
      let val = self.try_generate_expr(value_expr)?;
      let ty = if self.is_dimensions_expr(value_expr) {
        // `.dimensions` yields an owning rank-1 `array of u64` whose IR value is
        // a descriptor address, so the type is known even without an annotation.
        IrType::dynamic_array(IrType::U64, 1)
      } else {
        self.get_value_type(val)
      };
      (ty, Some(val))
    };

    // If this is a pointer, try to refine the type using semantic analysis
    // The semantic analyzer tracks pointer_to_type information for each pointer.
    // Note: many pointers are intentionally raw (e.g., `0 as pointer`) and
    // will not have a tracked target type — that's normal, not a bug.
    if matches!(ir_type, IrType::Ptr(_)) {
      if let Some(target_type) = self
        .pointer_target_type_from_initializer(value_expr)
        .or_else(|| self.get_pointer_target_type_from_semantic_analysis(&var_name))
      {
        ir_type = IrType::ptr(target_type);
      } else if let Some(value) = pre_generated_value
        && let IrType::Ptr(inner) = self.get_value_type(value)
        && !matches!(inner.as_ref(), IrType::Void)
      {
        // The semantic DB lookup misses function/test-case locals; the address
        // value already carries the pointee type in the IR.
        ir_type = IrType::Ptr(inner);
      }
    }

    // Global-scope definitions create IR globals (accessible from any function).
    // Function-local definitions use stack allocas. Synthetic loop variables are
    // function-local even at the top level (they live in the synthetic main).

    let (allocation, global_id) = if self.is_sibling_join(&var_name) {
      // Sibling join: reuse the slot allocated in a previous branch of the same
      // construct. Semantic analysis already verified the definite-assignment
      // join, so the slot exists.
      match self.lookup_var(&var_name) {
        Some(info) => {
          if let Some(gid) = info.global_id {
            // Globals: re-derive the address in the current block, because the
            // original `global_addr` ValueId may live in a sibling block and be
            // undefined here (same dominance concern as `emit_global_text_auto_free`).
            let ptr = self.builder.global_addr(gid);
            (ptr, Some(gid))
          } else {
            (info.allocation, None)
          }
        }
        None => ice!(
          "sibling join for '{}' has no existing slot — semantic analysis invariant violated",
          var_name
        ),
      }
    } else if is_global {
      let linkage = if var_def.is_export {
        Linkage::Export
      } else {
        Linkage::Internal
      };
      // Suite globals get a `suite::` prefix to avoid colliding with module globals;
      // user-module globals get a `module.` prefix so same-named exports across
      // modules stay distinct.
      let storage_name = self.global_storage_name(&var_name);
      let gid = self
        .builder
        .add_global(&storage_name, ir_type.clone(), linkage);
      let ptr = self.builder.global_addr(gid);
      (ptr, Some(gid))
    } else {
      let alloc = self.builder.alloca_named(ir_type.clone(), &var_name);
      (alloc, None)
    };

    // A lexicon is a 56-byte descriptor in the variable's slot; its entry and
    // index buffers are heap-allocated and owned by the descriptor (LDP-0005
    // §3.7). A literal is built directly in the slot; a stored source is copied
    // with `LexiconCopy`; an owned rvalue (a call result) is moved.
    if let IrType::Lexicon { value, .. } = &ir_type {
      let value_ty = (**value).clone();
      if let Expr::LexiconLiteral(literal) = value_expr {
        if global_id.is_none() {
          self.emit_owned_value_destroy(allocation, &ir_type);
        }
        self.initialize_lexicon_literal(allocation, &value_ty, literal)?;
        self.define_var(var_name, allocation, ir_type, global_id);
        return Ok(());
      }
      let new_value = if let Some(source) = pre_generated_value {
        if self.expr_reads_stored_owning_value(value_expr) {
          // A stored read (`value at r` on a lexicon reference) borrows the
          // origin descriptor; the new binding owns its own copy.
          self.emit_owned_value_copy(source, &ir_type)
        } else {
          // An rvalue descriptor (a call result) owns its buffers; transfer
          // ownership to the variable so the statement release does not free it.
          self.take_statement_temp(source);
          source
        }
      } else {
        // A stored lexicon place keeps its buffers; the new variable gets its
        // own descriptor and buffers (value semantics, LDP-0005 §2.1).
        let (container, _) = self.generate_lexicon_receiver(value_expr, Some(&value_ty))?;
        self.builder.lexicon_copy(container, value_ty.clone())
      };
      if global_id.is_none() {
        self.emit_owned_value_destroy(allocation, &ir_type);
      }
      self.builder.store(new_value, allocation);
      self.define_var(var_name, allocation, ir_type, global_id);
      return Ok(());
    }

    // `var xs as array of T? = [literal]`: build the descriptor at the inner
    // array type, then wrap it into the optional. The literal's element context
    // is the array element, never the optional wrapper (see the grammar note on
    // `array_type_core`).
    if let IrType::Optional(inner) = &ir_type
      && let IrType::DynamicArray { element, rank } = inner.as_ref()
      && let Expr::ArrayLiteral(arr_lit) = value_expr
    {
      let inner_type = (**inner).clone();
      let element = (**element).clone();
      let rank = *rank;
      // A fully constant literal folds as a present optional whose payload is
      // the array's own static data (LDP-0003 §2.1.6).
      if let Some(gid) = global_id
        && let Some(constant) = self.dynamic_array_constant(&element, rank, arr_lit)
      {
        self
          .builder
          .set_global_init(gid, Constant::Optional(Some(Box::new(constant))));
        self.define_var(var_name, allocation, ir_type, global_id);
        return Ok(());
      }
      let temporary = self
        .builder
        .alloca_named(inner_type.clone(), "optional_array_literal");
      self.initialize_dynamic_array_from_literal(temporary, &element, rank, arr_lit, &[], None)?;
      let descriptor = self.builder.load(temporary, inner_type);
      let wrapped = self.builder.some(descriptor);
      self.builder.store(wrapped, allocation);
      self.define_var(var_name, allocation, ir_type, global_id);
      return Ok(());
    }

    // A dynamic array is a descriptor in the variable's slot; its payload lives
    // in a separate buffer the descriptor owns (LDP-0003 §4.2.4).
    if let IrType::DynamicArray { element, rank } = &ir_type {
      // A module-level initialiser must be a compile-time constant, so when the
      // literal is fully constant its descriptor and every payload are folded
      // into static storage and module load performs no allocation
      // (LDP-0003 §2.1.6). The same applies to a copy of another constant array
      // global (`var copy as array of T = seed`). A non-constant initialiser
      // keeps the runtime construction below.
      let folded = match value_expr {
        Expr::ArrayLiteral(arr_lit) => self.dynamic_array_constant(element, *rank, arr_lit),
        Expr::Identifier(id) => self.array_global_constant(id.name(), &ir_type),
        _ => None,
      };
      if let Some(gid) = global_id
        && let Some(constant) = folded
      {
        self.builder.set_global_init(gid, constant);
        self.define_var(var_name, allocation, ir_type, global_id);
        return Ok(());
      }
      if let Expr::ArrayLiteral(arr_lit) = value_expr {
        let element = (**element).clone();
        let rank = *rank;
        // A `var` inside a loop body reuses one slot, so this construction
        // overwrites whatever the previous iteration left there. Releasing that
        // payload first is what makes repeated execution leak-free; on the first
        // execution the slot is zeroed, which the destructor treats as "nothing to
        // release". Globals are not released at all in this increment.
        if global_id.is_none() {
          self.emit_dynamic_array_destroy(allocation, ir_type.clone());
        }
        // Count-never-changes stack lowering (LDP-0003 §6.1.3): when the
        // declaration qualifies, the payload lives in a fixed frame slot.
        let stack_payload = match self.stack_lowering_plan(&var_name, &ir_type, value_expr) {
          Some((StackArrayPlan::Literal, count)) => Some(
            self
              .allocate_stack_array_payload(&ir_type, count)
              .ok_or_else(|| {
                CompileError::Generic(format!(
                  "cannot allocate a frame slot of {count} element(s) for '{var_name}'"
                ))
              })?,
          ),
          _ => None,
        };
        self.initialize_dynamic_array_from_literal(
          allocation,
          &element,
          rank,
          arr_lit,
          &[],
          stack_payload,
        )?;
        self.define_var(var_name, allocation, ir_type, global_id);
        return Ok(());
      }
    }

    // Use the pre-generated value (from above) to avoid redundant regeneration.
    // For the remaining (non-array-literal) paths, pre_generated_value is always
    // Some — see both branches of the `if` above.
    //
    // Initialising a dynamic array from another array *value* copies it (value
    // semantics, §3.1.1): the variable's value is the descriptor's address, so
    // load the descriptor and deep-copy its payload. The two variables then never
    // share a buffer. A call result already arrives as an owned descriptor value
    // and is moved into the variable as-is.
    let pre_generated_value = match (&ir_type, pre_generated_value) {
      (IrType::DynamicArray { .. }, Some(value))
        if matches!(self.get_value_type(value), IrType::Ptr(_)) =>
      {
        let loaded = self.builder.load(value, ir_type.clone());
        let copied = self.emit_dynamic_array_deep_copy(loaded, &ir_type);
        // `.dimensions` produced an owning temporary; the variable now has its
        // own deep copy, so release the temporary's payload immediately.
        if self.is_dimensions_expr(value_expr) {
          self.emit_dynamic_array_destroy(value, ir_type.clone());
        }
        Some(copied)
      }
      // An optional array built from an owning array value reads as a value:
      // load the descriptor and deep-copy it so the optional does not alias the
      // source (LDP-0003 §3.1.1). The literal case was handled in place above.
      (IrType::Optional(inner), Some(value))
        if matches!(inner.as_ref(), IrType::DynamicArray { .. })
          && matches!(self.get_value_type(value), IrType::Ptr(_)) =>
      {
        let inner_type = (**inner).clone();
        let loaded = self.builder.load(value, inner_type.clone());
        Some(self.emit_dynamic_array_deep_copy(loaded, &inner_type))
      }
      // Binding an optional array from another stored optional copies it; an
      // owned rvalue (a call result) moves instead (LDP-0003 §3.1.1).
      (IrType::Optional(inner), Some(value))
        if matches!(inner.as_ref(), IrType::DynamicArray { .. })
          && matches!(self.get_value_type(value), IrType::Optional(_))
          && self.expr_reads_stored_owning_value(value_expr) =>
      {
        Some(self.emit_optional_deep_copy_guarded(value, inner, &[]))
      }
      // `value of o` on a stored optional hands out the payload descriptor: a
      // binding needs its own copy. The optional wrap below still applies.
      (IrType::Optional(inner), Some(value))
        if matches!(inner.as_ref(), IrType::DynamicArray { .. })
          && matches!(self.get_value_type(value), IrType::DynamicArray { .. })
          && self.expr_reads_stored_owning_value(value_expr) =>
      {
        let inner_type = (**inner).clone();
        Some(self.emit_dynamic_array_deep_copy(value, &inner_type))
      }
      // `var xs as array of i32 = value of o` reads a stored payload, so the
      // binding copies it rather than aliasing the optional's buffer.
      (IrType::DynamicArray { .. }, Some(value))
        if matches!(self.get_value_type(value), IrType::DynamicArray { .. })
          && self.expr_reads_stored_owning_value(value_expr) =>
      {
        Some(self.emit_dynamic_array_deep_copy(value, &ir_type))
      }
      // Any owning aggregate bound from stored storage copies its buffers; an
      // owned rvalue is moved (LDP-0003 §3.1.1). The compiled copy carries the
      // partial-copy cleanup, so a failing allocation releases what it built
      // (Annex B).
      (_, Some(value))
        if self.type_owns_heap_data(&ir_type)
          && self.expr_reads_stored_owning_value(value_expr) =>
      {
        Some(self.emit_owned_value_copy(value, &ir_type))
      }
      (_, other) => other,
    };
    // An initialiser that reads another dynamic array's element only borrows
    // that array's payload, so the new variable gets its own copy
    // (LDP-0003 §3.1.1). A dynamic-array target was already copied above —
    // including the partial-index case, whose value is an inner descriptor
    // address — so a second copy here would leak the first.
    let pre_generated_value = match pre_generated_value {
      Some(value)
        if !matches!(ir_type, IrType::DynamicArray { .. })
          && Self::needs_deep_copy(&ir_type)
          && !self.type_owns_heap_data(&ir_type)
          && self.expr_borrows_dynamic_array_element(value_expr) =>
      {
        // An owning value read from an element was already copied above; this
        // keeps the scalar-only aggregate path (a word copy with no buffers)
        // for the types that own nothing.
        Some(self.builder.deep_copy(value, ir_type.clone()))
      }
      other => other,
    };
    let value = pre_generated_value.unwrap_or_else(|| {
      ice!("pre_generated_value is None — invariant violation in try_generate_var_def")
    });

    // Get the actual type of the generated value for type checking
    let value_type = self.get_value_type(value);

    // A variant constructor produces a variant struct until converted to its
    // enum type. For an optional enum target, convert to the enum first so the
    // optional wrapper stores the enum representation, not the variant's.
    let (value, value_type) = match &ir_type {
      IrType::Optional(inner) => {
        let inner_ir = inner.as_ref();
        if let (IrType::Struct { name: target_name }, IrType::Struct { name: value_name }) =
          (inner_ir, &value_type)
          && value_name != target_name
          && self.is_enum_variant_type(value_name, target_name)
        {
          let converted =
            self.generate_type_conversion(value, value_type.clone(), inner_ir.clone());
          let converted_type = self.get_value_type(converted);
          (converted, converted_type)
        } else {
          (value, value_type)
        }
      }
      _ => (value, value_type),
    };

    // For non-array types: check for type mismatch and convert if needed,
    // then store the value.
    let actual_value = if matches!(&ir_type, IrType::Struct { .. }) {
      if matches!(value_type, IrType::Ptr(_)) && !matches!(ir_type, IrType::Ptr(_)) {
        self.builder.load(value, ir_type.clone())
      } else {
        value
      }
    } else if value_type != ir_type {
      // Skip conversion if value is already a struct-based optional and target is Optional
      if Self::is_optional_struct_type(&value_type) && matches!(&ir_type, IrType::Optional(_)) {
        value
      } else {
        self.generate_type_conversion(value, value_type.clone(), ir_type.clone())
      }
    } else {
      value
    };

    // If declared type is T? but value is T, wrap as optional
    // Check both the original value type AND the actual (possibly converted) value type.
    let actual_value_type = self.get_value_type(actual_value);
    let actual_value = if let IrType::Optional(inner) = &ir_type {
      if !matches!(actual_value_type, IrType::Optional(_))
        && !Self::is_optional_struct_type(&actual_value_type)
      {
        self.build_optional_wrap(actual_value, inner)
      } else {
        actual_value
      }
    } else {
      actual_value
    };

    // A `var` inside a loop reuses one slot, so a later iteration overwrites
    // the previous value's payloads; release them first, exactly as the array
    // literal path does (LDP-0003 §2.1.8). A first execution sees zeroed
    // storage, which the destructors treat as "nothing to release".
    if global_id.is_none() && self.type_owns_heap_data(&ir_type) {
      // A `var` inside a loop reuses one slot, so a later iteration overwrites
      // the previous value's payloads; release them first, exactly as the array
      // literal path does (LDP-0003 §2.1.8). A first execution sees zeroed
      // storage, which the destructors treat as "nothing to release".
      if !self.type_owns_dynamic_array(&ir_type) {
        self.emit_owned_text_destroy(allocation, &ir_type);
      }
      self.emit_owned_value_destroy(allocation, &ir_type);
    }

    self.builder.store(actual_value, allocation);
    // The variable owns the initial value now, so the end-of-statement release
    // must not free it too (LDP-0003 §3.1.2, binding moves an rvalue).
    self.take_statement_temp(value);

    // Record a compile-time-constant initializer in the global itself (§5.29),
    // so the value travels with the global during module merge instead of living
    // only in a top-level `Store` (which the merge does not carry over).
    if let Some(gid) = global_id {
      // Aggregates (structs with array/text fields) fold through
      // `element_constant`; the scalar fold remains as a fallback.
      let constant = self.element_constant(value_expr, &ir_type).or_else(|| {
        match self.eval_const_typed(value_expr, Some(&ir_type)) {
          EvalResult::Value(cv) => Self::const_value_to_constant(&cv, &ir_type),
          EvalResult::Unknown | EvalResult::Trap => None,
        }
      });
      if let Some(constant) = constant {
        self.builder.set_global_init(gid, constant);
      }
    }

    // Track the allocation in the scope
    self.define_var(var_name, allocation, ir_type, global_id);
    Ok(())
  }

  /// The IR global name for a module- or suite-scope variable.
  fn global_storage_name(&self, var_name: &str) -> String {
    match (&self.suite_scope_name, &self.module_qualifier) {
      (Some(prefix), _) => format!("{}{}", prefix, var_name),
      (None, Some(qualifier)) => format!("{}.{}", qualifier, var_name),
      (None, None) => var_name.to_string(),
    }
  }

  /// Whether a definition is module-level storage (an IR global).
  ///
  /// A definition inside a loop body runs again on every pass, so it is a frame
  /// local even at the top level; a module-level initialiser is a compile-time
  /// constant (LDP-0003 §2.1.6).
  fn is_module_level_definition(&self, is_loop_var: bool) -> bool {
    !self.in_user_function && !is_loop_var && self.loop_stack.is_empty()
  }

  /// The expression inside parentheses, if any.
  fn ungrouped_expr(mut expr: &Expr) -> &Expr {
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    expr
  }

  /// The source spelling of a type with its outer `ref of` wrapper removed.
  fn effective_type_spelling(type_str: &str) -> &str {
    match TypeInference::strip_reference_prefix(type_str) {
      Some((_readonly, target)) => target,
      None => type_str,
    }
  }

  /// The bytes of a pure static binary literal, or `None` when the expression
  /// is not one (a variable, a call, or any computed value).
  fn static_binary_literal(expr: &Expr) -> Option<Vec<u8>> {
    let expr = Self::ungrouped_expr(expr);
    match expr {
      Expr::BinaryLiteral(literal) => Some(literal.bytes.clone()),
      _ => None,
    }
  }

  /// The bytes of a pure static text literal, or `None` when the expression is
  /// not one (an interpolated string, a variable, or a computed value).
  fn static_text_literal(expr: &Expr) -> Option<String> {
    let expr = Self::ungrouped_expr(expr);
    let Expr::StringLiteral(literal) = expr else {
      return None;
    };
    let mut text = String::new();
    for part in &literal.parts {
      match part {
        StringPart::Text(fragment) => text.push_str(&fragment.node),
        StringPart::EmbeddedValue(_) => return None,
      }
    }
    Some(text)
  }

  /// A raw-pointer view of an 8-byte pointer-like value. A reference carries the
  /// same address representation as a raw pointer, so this is a
  /// reinterpretation, not a conversion (LDP-0013 §3.1.4).
  fn ensure_raw_pointer(&mut self, value: ValueId) -> ValueId {
    match self.get_value_type(value) {
      IrType::Ptr(_) => value,
      IrType::Reference { .. } => self.builder.bitcast(value, IrType::raw_ptr()),
      other => ice!("expected a pointer-like value, got '{other}'"),
    }
  }

  /// The origin address a reference value designates. Count-carrying references
  /// point at a descriptor copy; storage references point at the origin slot.
  /// Both are the same 8-byte address in the IR.
  fn reference_address(&mut self, value: ValueId) -> ValueId {
    match self.get_value_type(value) {
      IrType::Reference { .. } => self.builder.bitcast(value, IrType::raw_ptr()),
      IrType::Ptr(_) => value,
      other => ice!("a reference value must be pointer-shaped, got '{other}'"),
    }
  }

  /// Add a hidden internal global holding static `binary` bytes for a raw-bytes
  /// literal. The interpreter materialises the initializer in static storage,
  /// so the descriptor and its bytes live for the whole program and are never
  /// released as heap buffers.
  fn add_static_binary_literal_global(&mut self, bytes: &[u8]) -> GlobalId {
    let mut qualifier = String::new();
    if let Some(suite) = &self.suite_scope_name {
      qualifier.push_str(suite);
    }
    if let Some(module) = &self.module_qualifier {
      if !qualifier.is_empty() {
        qualifier.push('_');
      }
      qualifier.push_str(module);
    }
    let qualifier: String = qualifier
      .chars()
      .map(|character| {
        if character.is_ascii_alphanumeric() {
          character
        } else {
          '_'
        }
      })
      .collect();
    let mut index = 0u64;
    loop {
      let candidate = if qualifier.is_empty() {
        format!("__lale_bin_literal_{index}")
      } else {
        format!("__lale_bin_literal_{qualifier}_{index}")
      };
      let exists = self.builder.module().global_id(&candidate).is_some()
        || self
          .builder
          .module()
          .globals
          .iter()
          .any(|global| global.name == candidate);
      if !exists {
        let gid =
          self
            .builder
            .add_global(&candidate, IrType::struct_ref("binary"), Linkage::Internal);
        self
          .builder
          .set_global_init(gid, Constant::Binary(bytes.to_vec()));
        return gid;
      }
      index += 1;
    }
  }

  /// A reference to a static raw-bytes literal, at the parameter's target type
  /// (`binary` for any literal accepted there, `byte` for a single byte).
  fn generate_static_binary_reference(
    &mut self,
    operand: &Expr,
    target: &IrType,
  ) -> CompileResult<ValueId> {
    let bytes = match Self::static_binary_literal(operand) {
      Some(bytes) => bytes,
      None => {
        return Err(CompileError::Generic(
          "expected a static binary literal for a literal reference argument".to_string(),
        ));
      }
    };
    match target {
      IrType::Struct { name } if name == "binary" => {
        let gid = self.add_static_binary_literal_global(&bytes);
        let address = self.builder.global_addr(gid);
        Ok(
          self
            .builder
            .bitcast(address, IrType::reference(IrType::struct_ref("binary"))),
        )
      }
      IrType::Byte => {
        let byte = match bytes.as_slice() {
          [byte] => *byte,
          _ => {
            return Err(CompileError::Generic(
              "a `readonly ref of byte` requires a one-byte literal (0x[NN])".to_string(),
            ));
          }
        };
        let gid = self.add_static_byte_literal_global(byte);
        let address = self.builder.global_addr(gid);
        Ok(
          self
            .builder
            .bitcast(address, IrType::reference(IrType::Byte)),
        )
      }
      other => Err(CompileError::Generic(format!(
        "a static binary literal cannot be a reference to '{other}'"
      ))),
    }
  }

  /// Add a hidden internal global holding a single static `byte` for the byte
  /// literal `0x[50]` when it is used as a reference target.
  fn add_static_byte_literal_global(&mut self, byte: u8) -> GlobalId {
    let mut qualifier = String::new();
    if let Some(suite) = &self.suite_scope_name {
      qualifier.push_str(suite);
    }
    if let Some(module) = &self.module_qualifier {
      if !qualifier.is_empty() {
        qualifier.push('_');
      }
      qualifier.push_str(module);
    }
    let qualifier: String = qualifier
      .chars()
      .map(|character| {
        if character.is_ascii_alphanumeric() {
          character
        } else {
          '_'
        }
      })
      .collect();
    let mut index = 0u64;
    loop {
      let candidate = if qualifier.is_empty() {
        format!("__lale_byte_literal_{index}")
      } else {
        format!("__lale_byte_literal_{qualifier}_{index}")
      };
      let exists = self.builder.module().global_id(&candidate).is_some()
        || self
          .builder
          .module()
          .globals
          .iter()
          .any(|global| global.name == candidate);
      if !exists {
        let gid = self
          .builder
          .add_global(&candidate, IrType::Byte, Linkage::Internal);
        self
          .builder
          .set_global_init(gid, Constant::Uint(byte as u64));
        return gid;
      }
      index += 1;
    }
  }

  /// Add a hidden internal global holding static `text` bytes for
  /// `ref to "literal"`. The interpreter materialises its initializer in static
  /// storage, so the descriptor and its bytes live for the whole program and are
  /// never released as heap buffers.
  fn add_static_ref_literal_global(&mut self, text: &str) -> GlobalId {
    let mut qualifier = String::new();
    if let Some(suite) = &self.suite_scope_name {
      qualifier.push_str(suite);
    }
    if let Some(module) = &self.module_qualifier {
      if !qualifier.is_empty() {
        qualifier.push('_');
      }
      qualifier.push_str(module);
    }
    let qualifier: String = qualifier
      .chars()
      .map(|character| {
        if character.is_ascii_alphanumeric() {
          character
        } else {
          '_'
        }
      })
      .collect();
    let mut index = 0u64;
    loop {
      let candidate = if qualifier.is_empty() {
        format!("__lale_ref_literal_{index}")
      } else {
        format!("__lale_ref_literal_{qualifier}_{index}")
      };
      let exists = self.builder.module().global_id(&candidate).is_some()
        || self
          .builder
          .module()
          .globals
          .iter()
          .any(|global| global.name == candidate);
      if !exists {
        let gid =
          self
            .builder
            .add_global(&candidate, IrType::struct_ref("text"), Linkage::Internal);
        self
          .builder
          .set_global_init(gid, Constant::String(text.to_string()));
        return gid;
      }
      index += 1;
    }
  }

  /// The address of the storage slot an expression designates, together with
  /// the slot's declared IR type. The expression must be a stored place:
  /// a variable, parameter, global, module-qualified global, struct field, or
  /// array element. Any reference along the projection path is dereferenced to
  /// its origin before the next field or element is addressed, while a
  /// top-level reference place returns the address of its own pointer slot (so
  /// callers can load the reference value). Identifier constant folding is
  /// deliberately bypassed: taking an address must see the live storage.
  fn storage_slot_address(&mut self, expr: &Expr) -> CompileResult<(ValueId, IrType)> {
    match Self::ungrouped_expr(expr) {
      Expr::Identifier(id) => {
        let name = self.identifier_var_name(id);
        if let Some(info) = self.lookup_var(&name) {
          let ptr = self.var_ptr(&info);
          return Ok((ptr, info.var_type));
        }
        if let Some((gid, ir_ty)) = self.lookup_imported_global(&name) {
          let ptr = self.builder.global_addr(gid);
          return Ok((ptr, ir_ty));
        }
        if id.path.len() == 2
          && let Some((gid, ir_ty)) = self.module_member_global_by_name(&id.path[0], &id.path[1])
        {
          let ptr = self.builder.global_addr(gid);
          return Ok((ptr, ir_ty));
        }
        Err(IrGenError::UndefinedVariable { name }.into())
      }
      Expr::MemberAccess(access) => {
        if let Some((gid, ir_ty)) = self.module_member_global(&access.object, &access.member.node) {
          let ptr = self.builder.global_addr(gid);
          return Ok((ptr, ir_ty));
        }
        let (base_ptr, base_type) = self.dereferenced_place_address(&access.object)?;
        let (field_index, field_type, struct_name) =
          self.struct_field_layout(&base_type, &access.member.node)?;
        let base = self.ensure_raw_pointer(base_ptr);
        let field_ptr = self
          .builder
          .get_field_ptr(base, struct_name.as_str(), field_index);
        Ok((field_ptr, field_type))
      }
      Expr::ArrayIndex(index) => {
        if let Some((descriptor, array_type)) = self.dynamic_array_operand_storage(&index.array)? {
          let (address, element_type) = self.dynamic_array_index_walk(
            descriptor,
            &array_type,
            &index.indices,
            &index.location,
          )?;
          return Ok((self.ensure_raw_pointer(address), element_type));
        }
        // A fixed `[N x T]` array is addressed from its own bytes.
        let (array_ptr, array_type) = self.storage_slot_address(&index.array)?;
        if !matches!(array_type, IrType::Array { .. }) {
          return Err(CompileError::Generic(format!(
            "indexing requires stored array storage, got '{array_type}'"
          )));
        }
        let (linear_index, element_type) =
          self.fixed_array_linear_index(&array_type, &index.indices, &index.location)?;
        let element_size = self.ir_type_size(&element_type);
        let size_const = self.builder.const_int(IrType::I64, element_size);
        let offset = self.builder.mul(linear_index, size_const, IrType::I64);
        let base = self.ensure_raw_pointer(array_ptr);
        let address = self.builder.add(base, offset, IrType::raw_ptr());
        Ok((address, element_type))
      }
      _ => Err(CompileError::Generic(format!(
        "`{}` does not designate stored storage (LDP-0013 §3.1.4)",
        ExpressionAnalyzer::expr_to_string(expr)
      ))),
    }
  }

  /// The address and effective type a place designates **through** a top-level
  /// reference: a reference-typed slot is loaded and its target storage is
  /// addressed, while an ordinary storage place is returned unchanged. The
  /// returned address is always a raw pointer.
  fn dereferenced_place_address(&mut self, expr: &Expr) -> CompileResult<(ValueId, IrType)> {
    let (slot_address, slot_type) = self.storage_slot_address(expr)?;
    match slot_type {
      IrType::Reference { target } => {
        let reference_type = IrType::Reference {
          target: target.clone(),
        };
        let reference = self.builder.load(slot_address, reference_type);
        let address = self.ensure_raw_pointer(reference);
        Ok((address, *target))
      }
      other => Ok((self.ensure_raw_pointer(slot_address), other)),
    }
  }

  /// The compile-time `u64` value of an extent or count expression.
  fn const_u64_expr(&self, expr: &Expr) -> Option<u64> {
    match self.eval_const_typed(expr, Some(&IrType::U64)) {
      EvalResult::Value(ConstValue::Uint(value)) => Some(value),
      EvalResult::Value(ConstValue::Int(value)) if value >= 0 => Some(value as u64),
      _ => None,
    }
  }

  /// The product of static extents, or `None` when a zero extent makes the
  /// array empty (such an array needs no payload slot at all).
  fn stacked_array_count_from_extents(extents: &[u64]) -> Option<u64> {
    if extents.contains(&0) {
      return None;
    }
    let count = extents
      .iter()
      .try_fold(1u64, |acc, extent| acc.checked_mul(*extent))?;
    (count > 0).then_some(count)
  }

  /// Decide whether this initialiser qualifies for stack lowering and, if so,
  /// which plan builds it and how many elements its frame slot needs
  /// (LDP-0003 §6.1.3).
  fn stack_array_plan(
    &self,
    value_expr: &Expr,
    array_type: &IrType,
  ) -> Option<(StackArrayPlan, u64)> {
    let IrType::DynamicArray { element, rank } = array_type else {
      return None;
    };
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return None;
    }
    let expr = Self::ungrouped_expr(value_expr);
    let (plan, count) = match expr {
      Expr::ArrayLiteral(literal) => {
        if literal.fill.is_some() {
          if literal.fill_dims.is_empty() {
            if *rank != 1 {
              return None;
            }
            let count = self.const_u64_expr(literal.fill_count.as_deref()?)?;
            (StackArrayPlan::Literal, count)
          } else {
            if literal.fill_dims.len() as u64 != *rank {
              return None;
            }
            let mut extents = Vec::with_capacity(literal.fill_dims.len());
            for extent in &literal.fill_dims {
              extents.push(self.const_u64_expr(extent)?);
            }
            (
              StackArrayPlan::Literal,
              Self::stacked_array_count_from_extents(&extents)?,
            )
          }
        } else {
          // A ragged or malformed literal is not a lowering candidate; the heap
          // path reports the shape error when it builds the literal.
          let Ok((extents, _)) = Self::rectangular_literal_shape(*rank, literal) else {
            return None;
          };
          (
            StackArrayPlan::Literal,
            Self::stacked_array_count_from_extents(&extents)?,
          )
        }
      }
      Expr::MemberAccess(access)
        if access.member.node == "dimensions" && self.is_dimensions_expr(expr) =>
      {
        // `.dimensions` returns a rank-1 `array of u64` with one element per
        // dimension of the operand — a compile-time-constant count.
        if !matches!(element.as_ref(), IrType::U64) || *rank != 1 {
          return None;
        }
        let object_type = self.lookup_expr_type(&access.object);
        let target = match TypeInference::strip_reference_prefix(&object_type) {
          Some((_, inner)) => inner.to_string(),
          None => object_type,
        };
        let object_rank = TypeInference::dynamic_array_rank(&target)?;
        (StackArrayPlan::Dimensions, object_rank)
      }
      // A copy (`var b as array of T = a`) keeps the heap in this increment:
      // it needs a copy-into-slot path, and a missed case simply stays on the
      // heap (LDP-0003 §6.1.3).
      _ => return None,
    };
    if count == 0 {
      return None;
    }
    let total_bytes = count.checked_mul(element_size as u64)?;
    // The interpreter's `compute_type_size` measures a slot in `i64`; a larger
    // demand keeps the heap so the checked allocation path reports it cleanly.
    if total_bytes > i64::MAX as u64 {
      return None;
    }
    Some((plan, count))
  }

  /// Whether a local array declaration qualifies for stack lowering, and the
  /// plan and constant count to build it (LDP-0003 §6.1.3).
  ///
  /// The semantic analyzer's per-variable flag is the gate: it has already
  /// cleared the flag for any escaping or resizing use, so a `true` flag here
  /// means the narrow escape check passed. Anything IR generation cannot decide
  /// returns `None`, which keeps the heap (fail closed).
  fn stack_lowering_plan(
    &self,
    var_name: &str,
    ir_type: &IrType,
    value_expr: &Expr,
  ) -> Option<(StackArrayPlan, u64)> {
    if !self.in_user_function || !self.loop_stack.is_empty() || self.is_sibling_join(var_name) {
      return None;
    }
    if !matches!(ir_type, IrType::DynamicArray { .. }) {
      return None;
    }
    let db_name = self.current_fn_db_name.as_deref()?;
    let manager = self.symbol_manager?;
    if !manager.function_variable_is_stack_lowerable(db_name, var_name) {
      return None;
    }
    self.stack_array_plan(value_expr, ir_type)
  }

  /// Allocate the frame slot a stack-lowered array's payload will live in.
  fn allocate_stack_array_payload(&mut self, array_type: &IrType, count: u64) -> Option<ValueId> {
    let IrType::DynamicArray { element, .. } = array_type else {
      return None;
    };
    let element_size = self.ir_type_size(element);
    if element_size <= 0 || count == 0 {
      return None;
    }
    let total_bytes = count.checked_mul(element_size as u64)?;
    if total_bytes > i64::MAX as u64 {
      return None;
    }
    let slot_type = IrType::Array {
      element: element.clone(),
      size: count,
    };
    let typed = self.builder.alloca_named(slot_type, "stack_payload");
    Some(self.builder.bitcast(typed, IrType::raw_ptr()))
  }

  /// The operand of a `.dimensions` access, through parentheses.
  fn dimensions_operand_expr(expr: &Expr) -> Option<&Expr> {
    match Self::ungrouped_expr(expr) {
      Expr::MemberAccess(access) if access.member.node == "dimensions" => Some(&access.object),
      _ => None,
    }
  }

  /// Generate a `.dimensions` binding whose payload lives in a fixed frame slot
  /// (LDP-0003 §6.1.3). The extents are copied into the slot and the rank-1
  /// descriptor points at it; the observable value matches the heap form.
  fn generate_stack_lowered_dimensions_var(
    &mut self,
    var_def: &VarDefStmt,
    ir_type: &IrType,
    count: u64,
    value_expr: &Expr,
  ) -> CompileResult<()> {
    let var_name = var_def.name.node.clone();
    let operand = Self::dimensions_operand_expr(value_expr).ok_or_else(|| {
      CompileError::Generic(format!(
        "stack-lowered `.dimensions` binding '{var_name}' has no dimension operand"
      ))
    })?;
    let (words, _rank) = self.dynamic_array_count_words(operand)?.ok_or_else(|| {
      CompileError::Generic(format!(
        "`.dimensions` requires array storage with a descriptor for '{var_name}'"
      ))
    })?;
    if words.len() as u64 != count {
      return Err(CompileError::Generic(format!(
        "stack-lowered `.dimensions` binding '{var_name}' has {} dimension word(s), but its \
         frame slot holds {count}",
        words.len()
      )));
    }
    let allocation = self.builder.alloca_named(ir_type.clone(), &var_name);
    let payload = self
      .allocate_stack_array_payload(ir_type, count)
      .ok_or_else(|| {
        CompileError::Generic(format!(
          "cannot allocate a frame slot of {count} element(s) for '{var_name}'"
        ))
      })?;
    for (index, word) in words.iter().enumerate() {
      let offset = self.builder.const_int(IrType::I64, (index as i64) * 8);
      let address = self.builder.add(payload, offset, IrType::raw_ptr());
      self.builder.store(*word, address);
    }
    let fields = crate::ir::dynamic_array_descriptor_fields(1).ok_or_else(|| {
      CompileError::Generic("no dynamic-array descriptor layout for rank 1".to_string())
    })?;
    let field_offset = |name: &str| -> CompileResult<u64> {
      fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.offset)
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic-array descriptor for rank 1 has no '{name}' field"
          ))
        })
    };
    self.builder.store(payload, allocation);
    let rank_word = self.builder.const_uint(IrType::U64, 1);
    let rank_address = self.add_descriptor_offset(allocation, field_offset("rank")?);
    self.builder.store(rank_word, rank_address);
    let count_word = self.builder.const_uint(IrType::U64, count);
    let count_address = self.add_descriptor_offset(allocation, field_offset("count")?);
    self.builder.store(count_word, count_address);
    let capacity_address = self.add_descriptor_offset(allocation, field_offset("capacity")?);
    self.builder.store(count_word, capacity_address);
    self.define_var(var_name, allocation, ir_type.clone(), None);
    Ok(())
  }

  /// Generate a declaration whose value is its stated shape (LDP-0003 §2.1.11).
  ///
  /// Only a zero-product array with constant extents reaches here: there are no
  /// element slots to initialise, so the whole value is the descriptor itself.
  /// Module-level storage emits that descriptor as static data (§2.1.6), while
  /// function-local storage builds it when the declaration executes.
  fn generate_shape_only_var_def(&mut self, var_def: &VarDefStmt) -> CompileResult<()> {
    let var_name = var_def.name.node.clone();
    let type_annotation = match &var_def.type_annotation {
      Some(annotation) => annotation,
      None => ice!(
        "'{}' has neither an initialiser nor a type annotation — semantic analysis should \
         have rejected it",
        var_name
      ),
    };
    let ir_type = self.type_name_to_ir_type(type_annotation);
    let (element, rank) = match &ir_type {
      IrType::DynamicArray { element, rank } => ((**element).clone(), *rank),
      _ => ice!(
        "'{}' has no initialiser but its type is '{ir_type}' — semantic analysis should have \
         rejected it",
        var_name
      ),
    };

    if self.is_module_level_definition(var_def.is_loop_var) {
      let extents = self.constant_extents(&type_annotation.array_dimensions, &var_def.location)?;
      let constant = Self::descriptor_constant(rank, &extents)?;
      let storage_name = match (&self.suite_scope_name, &self.module_qualifier) {
        (Some(prefix), _) => format!("{}{}", prefix, var_name),
        (None, Some(qualifier)) => format!("{}.{}", qualifier, var_name),
        (None, None) => var_name.clone(),
      };
      let linkage = if var_def.is_export {
        Linkage::Export
      } else {
        Linkage::Internal
      };
      let gid = self
        .builder
        .add_global(&storage_name, ir_type.clone(), linkage);
      self.builder.set_global_init(gid, constant);
      let ptr = self.builder.global_addr(gid);
      self.define_var(var_name, ptr, ir_type, Some(gid));
      return Ok(());
    }

    let extents = type_annotation
      .array_dimensions
      .iter()
      .map(|extent| self.try_generate_expr_with_resolved_type(extent, Some(&IrType::U64)))
      .collect::<CompileResult<Vec<_>>>()?;
    let allocation = self.builder.alloca_named(ir_type.clone(), &var_name);
    // A declaration inside a loop body reuses one slot; the descriptor is
    // overwritten here, so release whatever a previous iteration left.
    self.emit_dynamic_array_destroy(allocation, ir_type.clone());
    self.initialize_dynamic_array_from_extents(
      allocation,
      &element,
      rank,
      &extents,
      &var_def.location,
    )?;
    self.define_var(var_name, allocation, ir_type, None);
    Ok(())
  }

  /// Generate IR for an assignment (`x = expr` or `arr[i] = expr`).
  ///
  /// Strategy:
  /// 1. Generate the RHS expression into an SSA value.
  /// 2. If the target has indices (`arr[i]`), compute the array element
  ///    address via `compute_array_offset` (which emits BoundsCheck).
  /// 3. For simple assignments, look up the target variable's alloca/global
  ///    address and emit a Store instruction.
  /// 4. Insert type conversions if the RHS type differs from the target type.
  fn try_generate_assign(&mut self, assign: &AssignStmt) -> CompileResult<()> {
    // Get the target variable name (simple case: single-element path)
    if assign.target.node.len() == 1 {
      let var_name = &assign.target.node[0];

      // Look up the variable info (allocation and type)
      if let Some(var_info) = self.lookup_var(var_name) {
        let ptr = self.var_ptr(&var_info);
        if assign.indices.is_empty() {
          if matches!(var_info.var_type, IrType::DynamicArray { .. }) {
            // Whole-array reassignment (LDP-0003 §3.1.2): an lvalue right side
            // is deep-copied, an rvalue is moved, the target's old buffer is
            // released, then the new descriptor is stored. The copy happens
            // before the release, which makes `a = a` safe.
            let value =
              self.generate_owned_dynamic_array_value(&assign.value, &var_info.var_type)?;
            self.emit_dynamic_array_destroy(ptr, var_info.var_type.clone());
            self.builder.store(value, ptr);
            return Ok(());
          }
          if let IrType::Optional(inner) = &var_info.var_type
            && matches!(inner.as_ref(), IrType::DynamicArray { .. })
          {
            let optional_type = var_info.var_type.clone();
            let inner_type = (**inner).clone();
            self.assign_optional_dynamic_array(ptr, &optional_type, &inner_type, &assign.value)?;
            return Ok(());
          }
          // An owning aggregate follows value semantics on reassignment: a value
          // read from stored storage is deep-copied, an owned rvalue is moved,
          // and the old buffers are released before the new value is stored
          // (LDP-0003 §2.1.8, §3.1.1). The compiled copy carries the
          // partial-copy cleanup, so a failing allocation releases what it built
          // (Annex B).
          if self.type_owns_heap_data(&var_info.var_type) {
            let value =
              self.try_generate_expr_with_resolved_type(&assign.value, Some(&var_info.var_type))?;
            let value = self.coerce_optional_assignment(value, &var_info.var_type);
            let value = if self.expr_reads_stored_owning_value(&assign.value) {
              self.emit_owned_value_copy(value, &var_info.var_type)
            } else {
              self.take_statement_temp(value);
              value
            };
            if !self.type_owns_dynamic_array(&var_info.var_type) {
              self.emit_owned_text_destroy(ptr, &var_info.var_type);
            }
            self.emit_owned_value_destroy(ptr, &var_info.var_type);
            self.builder.store(value, ptr);
            return Ok(());
          }
          // Simple variable assignment: arr = [1, 2, 3]
          let value =
            self.try_generate_expr_with_resolved_type(&assign.value, Some(&var_info.var_type))?;
          let value = self.coerce_optional_assignment(value, &var_info.var_type);
          // A value read from a dynamic array's element borrows that array's
          // payload, so the target takes an independent copy (LDP-0003 §3.1.1).
          let value = if Self::needs_deep_copy(&var_info.var_type)
            && self.expr_borrows_dynamic_array_element(&assign.value)
          {
            self.builder.deep_copy(value, var_info.var_type.clone())
          } else {
            value
          };
          // The variable owns the stored value now (LDP-0003 §3.1.2). The
          // previous `text` / `binary` bytes are released first; the scope-exit
          // pass frees only the value that is live then (T-040). A parameter's
          // old value belongs to the caller's argument temporary, and a switch
          // payload binding aliases the enum's field, so neither is freed here.
          if !self.param_names.contains(var_name.as_str())
            && !self.borrowed_bindings.contains(&var_info.allocation)
            && self.type_owns_heap_data(&var_info.var_type)
            && !self.type_owns_dynamic_array(&var_info.var_type)
          {
            self.emit_owned_text_destroy(ptr, &var_info.var_type);
          }
          self.take_statement_temp(value);
          self.builder.store(value, ptr);
        } else {
          // Array element assignment: arr[i] = value (including a reference
          // variable: writes go through the copied `ptr`, LDP-0003 §3.1.4).
          if let Some(array_info) = self.lookup_var(var_name) {
            let array_layout = match &array_info.var_type {
              IrType::DynamicArray { .. } => Some((ptr, array_info.var_type.clone())),
              IrType::Reference { target }
                if matches!(target.as_ref(), IrType::DynamicArray { .. }) =>
              {
                let reference = self.builder.load(ptr, array_info.var_type.clone());
                Some((reference, target.as_ref().clone()))
              }
              _ => None,
            };
            if let Some((descriptor, array_type)) = array_layout {
              // A dynamic array writes through the descriptor: `ptr` at 0 and one
              // `count_i` word per dimension (LDP-0003 §4.2.4). A jagged element
              // recurses into the inner descriptor stored in the outer payload.
              let (target_addr, element_type) = self.dynamic_array_index_walk(
                descriptor,
                &array_type,
                &assign.indices,
                &assign.location,
              )?;
              // A partial index into a rectangular layer is a borrowed view, not
              // stored descriptor storage; semantic analysis rejects it, so a
              // descriptor here must be a stored inner array (jagged/nested).
              if matches!(element_type, IrType::DynamicArray { .. }) {
                let outer_rank = match &array_type {
                  IrType::DynamicArray { rank, .. } => *rank,
                  other => ice!("an indexed array target must be a dynamic array, got '{other}'"),
                };
                if (assign.indices.len() as u64) < outer_rank {
                  return Err(CompileError::Generic(
                    "assigning to a rectangular sub-array view is not supported (LDP-0003 §2.1.8)"
                      .to_string(),
                  ));
                }
                // Whole-sub-array assignment: the RHS is deep-copied when it
                // reads stored storage and moved when it is an owned rvalue; the
                // old inner array is released first (LDP-0003 §2.1.8, §8.1.2).
                let value =
                  self.generate_owned_dynamic_array_value(&assign.value, &element_type)?;
                self.emit_dynamic_array_destroy(target_addr, element_type.clone());
                self.builder.store(value, target_addr);
                return Ok(());
              }
              let value =
                self.try_generate_expr_with_resolved_type(&assign.value, Some(&element_type))?;
              let value = self.coerce_optional_assignment(value, &element_type);
              // An owning element follows value semantics: the stored value is
              // moved in when it is an rvalue this frame owns and copied when
              // it only borrows another array's payload; the element being
              // overwritten is released first (LDP-0003 §3.1.1).
              let value = if self.type_owns_heap_data(&element_type) {
                self.prepare_owned_element_store(target_addr, &element_type, &assign.value, value)
              } else {
                value
              };
              // The element owns the stored value now (LDP-0003 §3.1.1).
              self.take_statement_temp(value);
              self.builder.store(value, target_addr);
            }
          } else {
            return Err(
              IrGenError::UndefinedVariable {
                name: var_name.clone(),
              }
              .into(),
            );
          }
        }
      } else if assign.indices.is_empty()
        && let Some((gid, ir_ty)) = self.lookup_imported_global(var_name)
      {
        // Imported global (shared by reference, §5.4): write to the shared storage.
        let ptr = self.builder.global_addr(gid);
        self.assign_shared_global(ptr, &ir_ty, &assign.value)?;
      }
    }
    // Handle nested member assignment: obj.field = value
    if assign.target.node.len() == 2 {
      let obj_name = &assign.target.node[0];
      let field_name = &assign.target.node[1];

      if let Some(var_info) = self.lookup_var(obj_name) {
        // A reference-typed root reads through to its origin struct: the
        // write must land in the origin's field, not in the reference slot.
        let root_ptr = self.var_ptr(&var_info);
        let (obj_ptr, effective_type) = match &var_info.var_type {
          IrType::Reference { target } => {
            let reference = self.builder.load(root_ptr, var_info.var_type.clone());
            let origin = self.reference_address(reference);
            (origin, target.as_ref().clone())
          }
          other => (self.ensure_raw_pointer(root_ptr), other.clone()),
        };

        // Resolve the field from the object's **own** (reference-unwrapped)
        // type: a blind scan for the name can pick an unrelated struct that
        // shares it (every `optional_T` has a `value` field), reading or writing
        // the wrong offset (LDP-0003 §2.1.8).
        if let Ok((field_idx, field_type, type_name)) =
          self.struct_field_layout(&effective_type, field_name)
        {
          {
            let field_ptr = self
              .builder
              .get_field_ptr(obj_ptr, type_name.as_str(), field_idx);

            // `obj.field[i] = v`: a reference-typed field reads as its target
            // array; indexing goes through the copied descriptor pointer
            // (LDP-0003 §3.1.4). An `inline` field is the struct's own bytes, so
            // the write lands in place through the field address (§3.2.1).
            if !assign.indices.is_empty() {
              if matches!(field_type, IrType::Array { .. }) {
                let (linear_index, element_type) =
                  self.fixed_array_linear_index(&field_type, &assign.indices, &assign.location)?;
                let element_size = self.ir_type_size(&element_type);
                let size_const = self.builder.const_int(IrType::I64, element_size);
                let offset = self.builder.mul(linear_index, size_const, IrType::I64);
                let target_addr = self.builder.add(field_ptr, offset, IrType::raw_ptr());
                let value =
                  self.try_generate_expr_with_resolved_type(&assign.value, Some(&element_type))?;
                self.take_statement_temp(value);
                self.builder.store(value, target_addr);
                return Ok(());
              }
              let (array_type, descriptor) = match &field_type {
                // An owning array field is read as a descriptor value and
                // materialised in a slot that owns nothing. Its `ptr` word still
                // addresses the field's payload, so an element write lands in the
                // struct's buffer (LDP-0003 §2.1.8).
                IrType::DynamicArray { .. } => {
                  let (descriptor, array_type) =
                    self.owning_array_field_descriptor(obj_ptr, &effective_type, field_name)?;
                  (array_type, descriptor)
                }
                IrType::Reference { target }
                  if matches!(target.as_ref(), IrType::DynamicArray { .. }) =>
                {
                  let descriptor = self.builder.load(field_ptr, field_type.clone());
                  (target.as_ref().clone(), descriptor)
                }
                other => {
                  return Err(CompileError::Generic(format!(
                    "indexed assignment requires an array-valued field, but '{field_name}' has \
                     type '{other}'"
                  )));
                }
              };
              let (target_addr, element_type) = self.dynamic_array_index_walk(
                descriptor,
                &array_type,
                &assign.indices,
                &assign.location,
              )?;
              // A partial index into a rectangular layer is a borrowed view, not
              // stored descriptor storage; semantic analysis rejects it, so a
              // descriptor here must be a stored inner array (jagged/nested).
              if matches!(element_type, IrType::DynamicArray { .. }) {
                let outer_rank = match &array_type {
                  IrType::DynamicArray { rank, .. } => *rank,
                  other => ice!("an indexed array field must be a dynamic array, got '{other}'"),
                };
                if (assign.indices.len() as u64) < outer_rank {
                  return Err(CompileError::Generic(
                    "assigning to a rectangular sub-array view is not supported (LDP-0003 §2.1.8)"
                      .to_string(),
                  ));
                }
                // Whole-sub-array assignment: the RHS is deep-copied when it
                // reads stored storage and moved when it is an owned rvalue; the
                // old inner array is released first (LDP-0003 §2.1.8, §8.1.2).
                let value =
                  self.generate_owned_dynamic_array_value(&assign.value, &element_type)?;
                self.emit_dynamic_array_destroy(target_addr, element_type.clone());
                self.builder.store(value, target_addr);
                return Ok(());
              }
              let value =
                self.try_generate_expr_with_resolved_type(&assign.value, Some(&element_type))?;
              let value = self.coerce_optional_assignment(value, &element_type);
              let value = if self.type_owns_heap_data(&element_type) {
                self.prepare_owned_element_store(target_addr, &element_type, &assign.value, value)
              } else {
                value
              };
              self.take_statement_temp(value);
              self.builder.store(value, target_addr);
              return Ok(());
            }

            // A whole owning array field assignment (`s.items = other`) is
            // committed by rebuilding the containing value with the new field
            // and storing it back. The rebuild is independent of how the
            // interpreter materialises a field, and the old payload is released
            // first, after the new value is ready (LDP-0003 §2.1.8, §3.1.1).
            let is_owning_array_field = matches!(field_type, IrType::DynamicArray { .. })
              || matches!(&field_type, IrType::Optional(inner) if matches!(inner.as_ref(), IrType::DynamicArray { .. }));
            if is_owning_array_field {
              let new_value = match &field_type {
                IrType::DynamicArray { .. } => {
                  self.generate_owned_dynamic_array_value(&assign.value, &field_type)?
                }
                IrType::Optional(inner) => {
                  self.build_optional_dynamic_array_value(&field_type, inner, &assign.value)?
                }
                other => ice!("an owning array field cannot have type '{other}'"),
              };
              let struct_name = match &effective_type {
                IrType::Struct { name } => name.clone(),
                other => ice!("an owning array field of a non-struct value (type '{other}')"),
              };
              self.assign_stored_struct_field(
                obj_ptr,
                &effective_type,
                &struct_name,
                field_idx,
                &field_type,
                new_value,
              );
              return Ok(());
            }
            // A whole `inline` array field assignment (`s.values = other`)
            // copies the value's elements into the field's own bytes
            // (LDP-0003 §3.2.1). The value is evaluated once and its element
            // count is checked against the declared extents before any element
            // is written, so a mismatch never leaves the field half-written.
            if let Some(inline_field) = self.inline_field_ir_type(&type_name, field_name) {
              let typed_field_ptr = self.builder.get_field_ptr_typed(
                obj_ptr,
                type_name.clone(),
                field_idx,
                inline_field.clone(),
              );
              let field_address = self.builder.bitcast(typed_field_ptr, IrType::raw_ptr());
              let element = Self::innermost_array_element(&inline_field);
              let rank = Self::array_dimensions_from_ir_type(&inline_field).len() as u64;
              let dynamic_type = IrType::dynamic_array(element, rank);
              self.emit_inline_field_whole_assignment(
                field_address,
                &inline_field,
                &dynamic_type,
                field_name,
                &assign.value,
                &assign.location,
              )?;
              return Ok(());
            }

            let value =
              self.try_generate_expr_with_resolved_type(&assign.value, Some(&field_type))?;
            let value = self.coerce_optional_assignment(value, &field_type);
            // A value read from storage is an lvalue: the field needs its own
            // copy, and the value it overwrites must be released first
            // (LDP-0003 §3.1.1). A value read from a dynamic
            // array's element borrows that array's payload for the same reason.
            let value = if self.type_owns_heap_data(&field_type)
              && (self.expr_reads_stored_owning_value(&assign.value)
                || self.expr_borrows_dynamic_array_element(&assign.value))
            {
              self.emit_owned_value_copy(value, &field_type)
            } else if Self::needs_deep_copy(&field_type)
              && self.expr_borrows_dynamic_array_element(&assign.value)
            {
              self.builder.deep_copy(value, field_type.clone())
            } else {
              value
            };
            if !self.type_owns_dynamic_array(&field_type) {
              self.emit_owned_text_destroy(field_ptr, &field_type);
            }
            self.emit_owned_value_destroy(field_ptr, &field_type);
            // The field owns the stored value now (LDP-0003 §3.1.1).
            self.take_statement_temp(value);
            self.builder.store(value, field_ptr);
            return Ok(());
          }
        }
        return Err(
          IrGenError::UndefinedVariable {
            name: format!("{}.{}", obj_name, field_name),
          }
          .into(),
        );
      }

      // Module-qualified assignment: `math.e = value`.
      if let Some((gid, ir_ty)) = self.module_member_global_by_name(obj_name, field_name) {
        let ptr = self.builder.global_addr(gid);
        self.assign_shared_global(ptr, &ir_ty, &assign.value)?;
        return Ok(());
      }
    }

    // A nested field path (`o.inner.items = v`, `o.inner.items[i] = v`) is
    // rebuilt from the root **value**: a struct-typed field is stored as one
    // aggregate entry, so only a top-level struct's fields are addressable.
    // Each level is extracted, the final field is replaced, and every ancestor
    // is rebuilt with `insertfield` and stored back once (LDP-0003 §2.1.8).
    // The two-segment forms above keep their existing address-based fast path.
    if assign.target.node.len() >= 3 {
      let obj_name = &assign.target.node[0];
      if let Some(var_info) = self.lookup_var(obj_name) {
        let root_ptr = self.var_ptr(&var_info);
        // A reference-valued root or intermediate field is dereferenced: its
        // struct lives outside this root, so it is rebuilt on its own and
        // stored through the reference (LDP-0003 §3.1.4).
        let mut store_ptr = root_ptr;
        let mut current = self.builder.load(root_ptr, var_info.var_type.clone());
        let mut current_type = var_info.var_type.clone();
        if let Some((deref, target_type)) = self.deref_struct_reference(current, &current_type) {
          store_ptr = self.reference_address(current);
          current = deref;
          current_type = target_type;
        }
        // `(parent value, struct name, field index)`, root first.
        let mut ancestors: Vec<(ValueId, String, u32)> = Vec::new();
        for segment in &assign.target.node[1..assign.target.node.len() - 1] {
          let (index, field_type, struct_name) =
            self.struct_field_layout(&current_type, segment)?;
          ancestors.push((current, struct_name.clone(), index));
          current = self
            .builder
            .extract_field(current, &struct_name, index, field_type.clone());
          current_type = field_type;
          if let Some((deref, target_type)) = self.deref_struct_reference(current, &current_type) {
            store_ptr = self.reference_address(current);
            ancestors.clear();
            current = deref;
            current_type = target_type;
          }
        }
        let parent_value = current;
        let field_name = &assign.target.node[assign.target.node.len() - 1];
        let (field_index, field_type, struct_name) =
          self.struct_field_layout(&current_type, field_name)?;

        if !assign.indices.is_empty() {
          // An `inline` field's elements live in a slot the enclosing value was
          // loaded from, so the write goes through a materialised copy that is
          // rebuilt into the ancestry (LDP-0003 §3.2.1).
          if matches!(field_type, IrType::Array { .. }) {
            let field_value = self.builder.extract_field(
              parent_value,
              &struct_name,
              field_index,
              field_type.clone(),
            );
            let slot = self.builder.alloca(field_type.clone());
            self.builder.store(field_value, slot);
            let (linear_index, element_type) =
              self.fixed_array_linear_index(&field_type, &assign.indices, &assign.location)?;
            let element_size = self.ir_type_size(&element_type);
            let size_const = self.builder.const_int(IrType::I64, element_size);
            let offset = self.builder.mul(linear_index, size_const, IrType::I64);
            let target_addr = self.builder.add(slot, offset, IrType::raw_ptr());
            let value =
              self.try_generate_expr_with_resolved_type(&assign.value, Some(&element_type))?;
            self.take_statement_temp(value);
            self.builder.store(value, target_addr);
            let new_value = self.builder.load(slot, field_type.clone());
            let rebuilt = self.rebuild_field_value(
              parent_value,
              &struct_name,
              field_index,
              &field_type,
              new_value,
              &mut ancestors,
            );
            self.builder.store(rebuilt, store_ptr);
            return Ok(());
          }
          let (array_type, descriptor) = match &field_type {
            IrType::DynamicArray { .. } => {
              // Read the field as a descriptor value and materialise it in a
              // slot that owns nothing. Element writes reach the field's
              // payload, so no ancestor rebuild is needed (LDP-0003 §2.1.8).
              let field_value = self.builder.extract_field(
                parent_value,
                &struct_name,
                field_index,
                field_type.clone(),
              );
              let slot = self.builder.alloca(field_type.clone());
              self.builder.store(field_value, slot);
              (field_type.clone(), slot)
            }
            IrType::Reference { target }
              if matches!(target.as_ref(), IrType::DynamicArray { .. }) =>
            {
              let descriptor = self.builder.extract_field(
                parent_value,
                &struct_name,
                field_index,
                field_type.clone(),
              );
              (target.as_ref().clone(), descriptor)
            }
            other => {
              return Err(CompileError::Generic(format!(
                "indexed assignment requires an array-valued field, but '{field_name}' has \
                 type '{other}'"
              )));
            }
          };
          return self.assign_dynamic_array_element(
            descriptor,
            array_type,
            &assign.indices,
            &assign.value,
            &assign.location,
          );
        }

        let is_owning_array_field = matches!(field_type, IrType::DynamicArray { .. })
          || matches!(&field_type, IrType::Optional(inner) if matches!(inner.as_ref(), IrType::DynamicArray { .. }));
        let new_value = if is_owning_array_field {
          match &field_type {
            IrType::DynamicArray { .. } => {
              self.generate_owned_dynamic_array_value(&assign.value, &field_type)?
            }
            IrType::Optional(inner) => {
              self.build_optional_dynamic_array_value(&field_type, inner, &assign.value)?
            }
            other => ice!("an owning array field cannot have type '{other}'"),
          }
        } else if let Some(inline_field) = self.inline_field_ir_type(&struct_name, field_name) {
          let field_value = self.builder.extract_field(
            parent_value,
            &struct_name,
            field_index,
            inline_field.clone(),
          );
          let slot = self.builder.alloca(inline_field.clone());
          self.builder.store(field_value, slot);
          let element = Self::innermost_array_element(&inline_field);
          let rank = Self::array_dimensions_from_ir_type(&inline_field).len() as u64;
          let dynamic_type = IrType::dynamic_array(element, rank);
          self.emit_inline_field_whole_assignment(
            slot,
            &inline_field,
            &dynamic_type,
            field_name,
            &assign.value,
            &assign.location,
          )?;
          self.builder.load(slot, inline_field.clone())
        } else {
          let value =
            self.try_generate_expr_with_resolved_type(&assign.value, Some(&field_type))?;
          let value = self.coerce_optional_assignment(value, &field_type);
          // The same value-semantics rule as the two-segment path: a stored
          // value is copied and the overwritten field is released by
          // `rebuild_field_value` (LDP-0003 §3.1.1).
          let value = if self.type_owns_heap_data(&field_type)
            && (self.expr_reads_stored_owning_value(&assign.value)
              || self.expr_borrows_dynamic_array_element(&assign.value))
          {
            self.emit_owned_value_copy(value, &field_type)
          } else if Self::needs_deep_copy(&field_type)
            && self.expr_borrows_dynamic_array_element(&assign.value)
          {
            self.builder.deep_copy(value, field_type.clone())
          } else {
            value
          };
          self.take_statement_temp(value);
          value
        };
        let rebuilt = self.rebuild_field_value(
          parent_value,
          &struct_name,
          field_index,
          &field_type,
          new_value,
          &mut ancestors,
        );
        self.builder.store(rebuilt, store_ptr);
        return Ok(());
      }
    }
    Ok(())
  }

  /// Replace one field of a struct *value* and rebuild every ancestor, returning
  /// the new root value (LDP-0003 §2.1.8).
  ///
  /// The replaced field's old payload is released before the new value is
  /// inserted, so `o.inner.items = o.inner.items` stays safe.
  fn rebuild_field_value(
    &mut self,
    parent_value: ValueId,
    struct_name: &str,
    field_index: u32,
    field_type: &IrType,
    new_value: ValueId,
    ancestors: &mut Vec<(ValueId, String, u32)>,
  ) -> ValueId {
    let previous =
      self
        .builder
        .extract_field(parent_value, struct_name, field_index, field_type.clone());
    self.emit_register_value_destroy(previous, field_type);
    self.emit_register_text_destroy(previous, field_type);
    let mut rebuilt = self
      .builder
      .insert_field(parent_value, struct_name, field_index, new_value);
    while let Some((parent, name, index)) = ancestors.pop() {
      rebuilt = self.builder.insert_field(parent, &name, index, rebuilt);
    }
    rebuilt
  }

  /// Resolve a field of a struct *value* to its index, IR type, and defining
  /// struct name (LDP-0003 §2.1.8).
  fn struct_field_layout(
    &self,
    struct_type: &IrType,
    field_name: &str,
  ) -> CompileResult<(u32, IrType, String)> {
    let IrType::Struct { name } = struct_type else {
      return Err(CompileError::Generic(format!(
        "a field path requires a struct value, got '{struct_type}'"
      )));
    };
    if let Some((index, field_type)) = self.builder.module().struct_def(name).and_then(|def| {
      def
        .fields
        .iter()
        .position(|(field, _)| field == field_name)
        .map(|index| (index as u32, def.fields[index].1.clone()))
    }) {
      return Ok((index, field_type, name.clone()));
    }
    // `text` and `binary` are defined in builtins.lale, which is merged into
    // the production module before IR generation. Standalone IR generation
    // (for example an FFI-return test that compiles a snippet without the
    // builtins prelude) still reads their fields, so fall back to the same
    // builtin layout the analyzer uses.
    let builtin_field = match (name.as_str(), field_name) {
      ("text", "ptr") | ("binary", "ptr") => Some((0, IrType::raw_ptr())),
      ("text", "bytes") | ("binary", "bytes") => Some((1, IrType::U64)),
      ("text", "chars") => Some((2, IrType::U64)),
      _ => None,
    };
    match builtin_field {
      Some((index, field_type)) => Ok((index, field_type, name.clone())),
      None => Err(CompileError::Generic(format!(
        "'{name}' has no field '{field_name}'"
      ))),
    }
  }

  /// Dereference a `ref of struct` value so a field path can walk it
  /// (LDP-0003 §3.1.4). Returns the loaded struct and its type.
  fn deref_struct_reference(
    &mut self,
    value: ValueId,
    value_type: &IrType,
  ) -> Option<(ValueId, IrType)> {
    let IrType::Reference { target } = value_type else {
      return None;
    };
    if !matches!(target.as_ref(), IrType::Struct { .. }) {
      return None;
    }
    let loaded = self.load_reference_target(value, target.as_ref());
    Some((loaded, target.as_ref().clone()))
  }

  /// Produce an owned dynamic-array value for a whole-array consumer (a `var`
  /// binding or an assignment target).
  ///
  /// A literal is constructed directly into a temporary slot. An lvalue right
  /// side (`a = b`, `a = m[1]`) is deep-copied so the source keeps its payload.
  /// An rvalue right side (`a = f()`, `a = xs.dimensions`) is moved: its
  /// ownership transfers to the caller and the statement-temporary registry no
  /// longer releases it (LDP-0003 §3.1.2, "Reassignment — rvalue moves, lvalue
  /// copies").
  fn generate_owned_dynamic_array_value(
    &mut self,
    expr: &Expr,
    array_type: &IrType,
  ) -> CompileResult<ValueId> {
    let IrType::DynamicArray { element, rank } = array_type else {
      return Err(CompileError::Generic(format!(
        "expected a dynamic-array value, got '{array_type}'"
      )));
    };
    if let Expr::ArrayLiteral(literal) = expr {
      let slot = self.builder.alloca(array_type.clone());
      self.initialize_dynamic_array_from_literal(slot, element, *rank, literal, &[], None)?;
      return Ok(self.builder.load(slot, array_type.clone()));
    }
    let value = self.try_generate_expr_with_resolved_type(expr, Some(array_type))?;
    let value = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
      self.builder.load(value, array_type.clone())
    } else {
      value
    };
    if self.is_dynamic_array_lvalue(expr) {
      // A named place (or a stored inner row): the owner keeps its payload, so
      // the consumer takes an independent copy.
      Ok(self.emit_dynamic_array_deep_copy(value, array_type))
    } else {
      // An rvalue this statement owns: move it out of the temporary registry.
      self.take_statement_temp(value);
      Ok(value)
    }
  }

  /// Assign to a variable of type `array of T?` (LDP-0003 §2.1.8, Annex B).
  ///
  /// The right side may be a literal (built at the inner array type), another
  /// optional (copied when it names stored storage, moved when it is an rvalue),
  /// an owning array value (copied when stored), or `nothing`. The previous
  /// payload is released only after the new value is ready, so `a = a` is safe
  /// and a failure leaves the target unchanged.
  fn assign_optional_dynamic_array(
    &mut self,
    ptr: ValueId,
    optional_type: &IrType,
    inner: &IrType,
    value_expr: &Expr,
  ) -> CompileResult<()> {
    let value = self.build_optional_dynamic_array_value(optional_type, inner, value_expr)?;
    self.emit_optional_dynamic_array_destroy(ptr, inner);
    self.builder.store(value, ptr);
    self.take_statement_temp(value);
    Ok(())
  }

  /// Build the optional value an `array of T?` target takes from `value_expr`,
  /// without touching the target. A literal is built at the inner array type, a
  /// stored optional or owning array is copied, and an owned rvalue is moved
  /// (LDP-0003 §2.1.8, Annex B).
  fn build_optional_dynamic_array_value(
    &mut self,
    optional_type: &IrType,
    inner: &IrType,
    value_expr: &Expr,
  ) -> CompileResult<ValueId> {
    let (element, rank) = match inner {
      IrType::DynamicArray { element, rank } => ((**element).clone(), *rank),
      other => {
        return Err(CompileError::Generic(format!(
          "optional array assignment: inner type '{other}' is not an array"
        )));
      }
    };
    let value = match value_expr {
      Expr::ArrayLiteral(literal) => {
        let temporary = self
          .builder
          .alloca_named(inner.clone(), "optional_array_literal");
        self.initialize_dynamic_array_from_literal(
          temporary,
          &element,
          rank,
          literal,
          &[],
          None,
        )?;
        let descriptor = self.builder.load(temporary, inner.clone());
        self.builder.some(descriptor)
      }
      Expr::NothingExpr => self.build_optional_none(inner),
      _ => {
        let value = self.try_generate_expr_with_resolved_type(value_expr, Some(optional_type))?;
        match self.get_value_type(value) {
          IrType::Optional(_) => {
            if self.expr_reads_stored_owning_value(value_expr) {
              let frames = self.copy_frames.clone();
              self.emit_optional_deep_copy_guarded(value, inner, &frames)
            } else {
              value
            }
          }
          IrType::Ptr(_) => {
            let loaded = self.builder.load(value, inner.clone());
            let frames = self.copy_frames.clone();
            let copied = self.emit_dynamic_array_deep_copy_guarded(loaded, inner, &frames);
            self.builder.some(copied)
          }
          IrType::DynamicArray { .. } => {
            let moved = !self.expr_reads_stored_owning_value(value_expr);
            let descriptor = if moved {
              value
            } else {
              let frames = self.copy_frames.clone();
              self.emit_dynamic_array_deep_copy_guarded(value, inner, &frames)
            };
            let wrapped = self.builder.some(descriptor);
            if moved {
              // The optional owns the payload now; the argument-site temporary
              // must not release it as well (LDP-0003 §3.1.2).
              self.take_statement_temp(descriptor);
            }
            wrapped
          }
          _ => value,
        }
      }
    };
    Ok(value)
  }

  /// Read an owning array field as a descriptor value in a slot that owns
  /// nothing.
  ///
  /// The returned slot is a descriptor *copy*: element addresses computed from
  /// it point into the container's payload, which is what makes reads, writes,
  /// and `ref to` reach the origin whatever layout the interpreter gives the
  /// field (LDP-0003 §2.1.8).
  fn owning_array_field_descriptor(
    &mut self,
    obj_ptr: ValueId,
    struct_type: &IrType,
    field_name: &str,
  ) -> CompileResult<(ValueId, IrType)> {
    let struct_name = match struct_type {
      IrType::Struct { name } => name.clone(),
      other => {
        return Err(CompileError::Generic(format!(
          "an owning array field requires a struct value, got '{other}'"
        )));
      }
    };
    let (index, field_type) = match self
      .builder
      .module()
      .struct_def(&struct_name)
      .and_then(|def| {
        def
          .fields
          .iter()
          .position(|(name, _)| name == field_name)
          .map(|index| (index as u32, def.fields[index].1.clone()))
      }) {
      Some(found) => found,
      None => {
        return Err(CompileError::Generic(format!(
          "'{struct_name}' has no field '{field_name}'"
        )));
      }
    };
    let object = self.builder.load(obj_ptr, struct_type.clone());
    let descriptor = self
      .builder
      .extract_field(object, &struct_name, index, field_type.clone());
    let slot = self.builder.alloca(field_type.clone());
    self.builder.store(descriptor, slot);
    Ok((slot, field_type))
  }

  /// Replace one field of a stored struct value and write the struct back.
  ///
  /// Rebuilding the containing value keeps every other field intact, and
  /// releasing the old field payload first makes `s.items = s.items` safe
  /// (LDP-0003 §2.1.8, §3.1.1).
  fn assign_stored_struct_field(
    &mut self,
    obj_ptr: ValueId,
    struct_type: &IrType,
    struct_name: &str,
    field_index: u32,
    field_type: &IrType,
    new_value: ValueId,
  ) {
    let object = self.builder.load(obj_ptr, struct_type.clone());
    let previous = self
      .builder
      .extract_field(object, struct_name, field_index, field_type.clone());
    self.emit_register_value_destroy(previous, field_type);
    let updated = self
      .builder
      .insert_field(object, struct_name, field_index, new_value);
    self.builder.store(updated, obj_ptr);
  }

  /// Assign one element of an owning dynamic-array field, reached through a
  /// descriptor the caller materialised (LDP-0003 §2.1.8).
  fn assign_dynamic_array_element(
    &mut self,
    descriptor: ValueId,
    array_type: IrType,
    indices: &[Expr],
    value_expr: &Expr,
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let (target_addr, element_type) =
      self.dynamic_array_index_walk(descriptor, &array_type, indices, location)?;
    if matches!(element_type, IrType::DynamicArray { .. }) {
      let outer_rank = match &array_type {
        IrType::DynamicArray { rank, .. } => *rank,
        other => ice!("an indexed array field must be a dynamic array, got '{other}'"),
      };
      if (indices.len() as u64) < outer_rank {
        return Err(CompileError::Generic(
          "assigning to a rectangular sub-array view is not supported (LDP-0003 §2.1.8)"
            .to_string(),
        ));
      }
      let value = self.generate_owned_dynamic_array_value(value_expr, &element_type)?;
      self.emit_dynamic_array_destroy(target_addr, element_type.clone());
      self.builder.store(value, target_addr);
      return Ok(());
    }
    let value = self.try_generate_expr_with_resolved_type(value_expr, Some(&element_type))?;
    let value = self.coerce_optional_assignment(value, &element_type);
    let value = if self.type_owns_heap_data(&element_type) {
      self.prepare_owned_element_store(target_addr, &element_type, value_expr, value)
    } else {
      value
    };
    self.take_statement_temp(value);
    self.builder.store(value, target_addr);
    Ok(())
  }

  /// Copy a stored RHS when value semantics require it and release the element
  /// being overwritten. A lexicon element's RHS is copied from a stored place
  /// with `LexiconCopy` and its old descriptor is destroyed at its address
  /// (LDP-0005 §3.7.3); every other owning element keeps the LDP-0003 rules.
  fn prepare_owned_element_store(
    &mut self,
    target_addr: ValueId,
    element_type: &IrType,
    rhs: &Expr,
    value: ValueId,
  ) -> ValueId {
    if matches!(element_type, IrType::Lexicon { .. }) {
      let value = if matches!(self.get_value_type(value), IrType::Ptr(_))
        || Self::expr_is_lexicon_place(rhs)
      {
        self.emit_owned_value_copy(value, element_type)
      } else {
        value
      };
      self.builder.destroy(target_addr, element_type.clone());
      value
    } else {
      let value = if self.expr_borrows_dynamic_array_element(rhs) {
        self.emit_owned_value_copy(value, element_type)
      } else {
        value
      };
      let previous = self.builder.load(target_addr, element_type.clone());
      self.builder.destroy(previous, element_type.clone());
      value
    }
  }

  /// Assign to a global owned by the merged module (an imported or
  /// module-qualified global). The target is shared storage, so its old value
  /// is released before the new one is stored, and a stored RHS is copied
  /// (LDP-0003 §2.1.8, §3.1.1).
  fn assign_shared_global(
    &mut self,
    ptr: ValueId,
    ty: &IrType,
    value_expr: &Expr,
  ) -> CompileResult<()> {
    if matches!(ty, IrType::DynamicArray { .. }) {
      let value = self.generate_owned_dynamic_array_value(value_expr, ty)?;
      self.emit_dynamic_array_destroy(ptr, ty.clone());
      self.builder.store(value, ptr);
      return Ok(());
    }
    if let IrType::Optional(inner) = ty
      && matches!(inner.as_ref(), IrType::DynamicArray { .. })
    {
      self.assign_optional_dynamic_array(ptr, ty, inner, value_expr)?;
      return Ok(());
    }
    let value = self.try_generate_expr_with_resolved_type(value_expr, Some(ty))?;
    let value = self.coerce_optional_assignment(value, ty);
    if self.type_owns_heap_data(ty) {
      let value = if self.expr_reads_stored_owning_value(value_expr) {
        self.emit_owned_value_copy(value, ty)
      } else {
        self.take_statement_temp(value);
        value
      };
      if !self.type_owns_dynamic_array(ty) {
        self.emit_owned_text_destroy(ptr, ty);
      }
      self.emit_owned_value_destroy(ptr, ty);
      self.builder.store(value, ptr);
    } else {
      self.take_statement_temp(value);
      self.builder.store(value, ptr);
    }
    Ok(())
  }

  /// Generate a `grow` statement (LDP-0003 §2.1.8).
  ///
  /// Evaluation order is normative: the amount is evaluated once; `0` is a
  /// no-op and does not evaluate the initialiser; `nothing` skips the grow; the
  /// count/shape is checked before anything is allocated; and the new
  /// descriptor is committed last, so a failure leaves the target unchanged.
  fn try_generate_grow(&mut self, grow: &GrowStmt) -> CompileResult<()> {
    let target = self.resolve_resize_target(&grow.target, &grow.indices, &grow.location)?;
    let (element, rank) = match &target.array_type {
      IrType::DynamicArray { element, rank } => ((**element).clone(), *rank),
      other => {
        return Err(CompileError::Generic(format!(
          "`grow` target is not a dynamic array ('{other}')"
        )));
      }
    };
    match (rank, grow.dimension) {
      (1, None) => self.emit_rank_one_grow(
        &target,
        &element,
        &grow.amount,
        &grow.value,
        grow.amount_from_value,
        &grow.location,
      )?,
      (1, Some(_)) => {
        return Err(CompileError::Generic(
          "a rank-1 array keeps `grow xs by k`".to_string(),
        ));
      }
      (_, Some(dimension)) if dimension >= 1 => self.emit_rectangular_grow(
        &target,
        &element,
        rank,
        dimension as u64,
        &grow.amount,
        &grow.value,
        grow.amount_from_value,
        &grow.location,
      )?,
      (_, Some(dimension)) => {
        return Err(CompileError::Generic(format!(
          "dimension {dimension} is not positive"
        )));
      }
      (_, None) => {
        return Err(CompileError::Generic(
          "a rectangular grow needs `dimension d of`".to_string(),
        ));
      }
    }
    self.commit_resize_target(&target);
    Ok(())
  }

  /// Generate a `shrink` statement: evaluate the amount once, check it against
  /// the selected extent, then destruct the removed elements and commit.
  fn try_generate_shrink(&mut self, shrink: &ShrinkStmt) -> CompileResult<()> {
    let target = self.resolve_resize_target(&shrink.target, &shrink.indices, &shrink.location)?;
    let (element, rank) = match &target.array_type {
      IrType::DynamicArray { element, rank } => ((**element).clone(), *rank),
      other => {
        return Err(CompileError::Generic(format!(
          "`shrink` target is not a dynamic array ('{other}')"
        )));
      }
    };
    match (rank, shrink.dimension) {
      (1, None) => {
        self.emit_rank_one_shrink(&target, &element, &shrink.amount, &shrink.location)?
      }
      (1, Some(_)) => {
        return Err(CompileError::Generic(
          "a rank-1 array keeps `shrink xs by k`".to_string(),
        ));
      }
      (_, Some(dimension)) if dimension >= 1 => self.emit_rectangular_shrink(
        &target,
        &element,
        rank,
        dimension as u64,
        &shrink.amount,
        &shrink.location,
      )?,
      (_, Some(dimension)) => {
        return Err(CompileError::Generic(format!(
          "dimension {dimension} is not positive"
        )));
      }
      (_, None) => {
        return Err(CompileError::Generic(
          "a rectangular shrink needs `dimension d of`".to_string(),
        ));
      }
    }
    self.commit_resize_target(&target);
    Ok(())
  }

  /// Resolve a resize target to its descriptor address and declared type.
  ///
  /// A struct field is read as a descriptor *value* and its container is rebuilt
  /// after the resize; every other target designates stored descriptor words, so
  /// it is updated in place. A nested field path (`o.inner.items`) rebuilds every
  /// ancestor (LDP-0003 §2.1.8).
  fn resolve_resize_target(
    &mut self,
    target: &Spanned<Vec<String>>,
    indices: &[Expr],
    location: &SourceLocation,
  ) -> CompileResult<ResizeTarget> {
    if target.node.len() >= 2 && indices.is_empty() {
      let object_name = &target.node[0];
      // The object may be a local, a module global, or an imported global
      // (shared storage in the exporter's module, LDP-0003 §2.1.6).
      let (root_ptr, root_type) = match self.lookup_var(object_name) {
        Some(info) => (self.var_ptr(&info), info.var_type),
        None => match self.lookup_imported_global(object_name) {
          Some((gid, ir_type)) => (self.builder.global_addr(gid), ir_type),
          None => {
            return Err(CompileError::Generic(format!(
              "resize target object '{object_name}' is not in scope"
            )));
          }
        },
      };

      // Walk the struct values, exactly as a nested assignment target does: the
      // path is rebuilt from the root value, so the resize commits through one
      // store and does not depend on a field's addressability.
      let mut store_ptr = root_ptr;
      let mut current = self.builder.load(root_ptr, root_type.clone());
      let mut current_type = root_type;
      if let Some((deref, target_type)) = self.deref_struct_reference(current, &current_type) {
        store_ptr = self.reference_address(current);
        current = deref;
        current_type = target_type;
      }
      let mut ancestors: Vec<(ValueId, String, u32)> = Vec::new();
      for segment in &target.node[1..target.node.len() - 1] {
        let (index, field_type, struct_name) = self.struct_field_layout(&current_type, segment)?;
        ancestors.push((current, struct_name.clone(), index));
        current = self
          .builder
          .extract_field(current, &struct_name, index, field_type.clone());
        current_type = field_type;
        if let Some((deref, target_type)) = self.deref_struct_reference(current, &current_type) {
          store_ptr = self.reference_address(current);
          ancestors.clear();
          current = deref;
          current_type = target_type;
        }
      }

      let field_name = &target.node[target.node.len() - 1];
      let (field_index, field_type, struct_name) =
        self.struct_field_layout(&current_type, field_name)?;
      let descriptor_value =
        self
          .builder
          .extract_field(current, &struct_name, field_index, field_type.clone());
      let slot = self.builder.alloca(field_type.clone());
      self.builder.store(descriptor_value, slot);
      return Ok(ResizeTarget {
        descriptor: slot,
        array_type: field_type.clone(),
        field: Some(ResizeFieldCommit {
          store_ptr,
          parent_value: current,
          ancestors,
          struct_name,
          field_index,
        }),
      });
    }

    let expr = Self::resize_target_expr(&target.node, indices, location);
    let Some((descriptor, array_type)) = self.dynamic_array_storage(&expr)? else {
      return Err(CompileError::Generic(format!(
        "resize target '{}' is not a stored dynamic array",
        target.node.join(".")
      )));
    };
    Ok(ResizeTarget {
      descriptor,
      array_type,
      field: None,
    })
  }

  /// Rebuild a containing struct after a field resize (the aggregate-field
  /// rule: the field is replaced in the value and the value is stored back).
  ///
  /// The old descriptor is not destroyed: the resize already released or reused
  /// its payload, and the commit only replaces the descriptor value.
  fn commit_resize_target(&mut self, target: &ResizeTarget) {
    let Some(field) = &target.field else {
      return;
    };
    let descriptor_value = self
      .builder
      .load(target.descriptor, target.array_type.clone());
    let mut rebuilt = self.builder.insert_field(
      field.parent_value,
      &field.struct_name,
      field.field_index,
      descriptor_value,
    );
    let mut ancestors = field.ancestors.clone();
    while let Some((parent, name, index)) = ancestors.pop() {
      rebuilt = self.builder.insert_field(parent, &name, index, rebuilt);
    }
    self.builder.store(rebuilt, field.store_ptr);
  }

  /// Build the expression a resize target denotes, so the existing storage and
  /// indexing machinery can resolve it (`rows[1]`, `bag.rows[1]`, …).
  fn resize_target_expr(target: &[String], indices: &[Expr], location: &SourceLocation) -> Expr {
    let mut expr = Expr::Identifier(IdentifierExpr {
      path: vec![target[0].clone()],
      location: location.clone(),
    });
    for segment in &target[1..] {
      expr = Expr::MemberAccess(MemberAccess {
        object: Box::new(expr),
        member: Spanned::new(segment.clone(), location.clone()),
        location: location.clone(),
      });
    }
    if !indices.is_empty() {
      expr = Expr::ArrayIndex(ArrayIndex {
        array: Box::new(expr),
        indices: indices.to_vec(),
        location: location.clone(),
      });
    }
    expr
  }

  /// Generate the amount expression, typed `u64 in <elements>`.
  fn generate_resize_amount(
    &mut self,
    amount: &Expr,
    _location: &SourceLocation,
  ) -> CompileResult<ValueId> {
    let value = self.try_generate_expr_with_resolved_type(amount, Some(&IrType::U64))?;
    match self.get_value_type(value) {
      IrType::U64 => Ok(value),
      IrType::I64
      | IrType::I32
      | IrType::U32
      | IrType::I16
      | IrType::U16
      | IrType::I8
      | IrType::U8 => Ok(self.builder.bitcast(value, IrType::U64)),
      other => Err(CompileError::Generic(format!(
        "the resize amount must be `u64 in <elements>`, got '{other}'"
      ))),
    }
  }

  /// Evaluate a grow initialiser exactly once and return an owned descriptor.
  ///
  /// The expression is evaluated in the current block. An optional initialiser
  /// branches: an absent value jumps to `done` (the grow is skipped), and a
  /// present value leaves the builder positioned on the present path.
  fn resize_initializer(
    &mut self,
    value: &Expr,
    target: &IrType,
    _location: &SourceLocation,
    done: BlockId,
  ) -> CompileResult<ResizeInitializer> {
    if matches!(value, Expr::NothingExpr) {
      return Ok(ResizeInitializer::Skip);
    }
    let init_type = self.resize_init_value_type(value, target);
    if !matches!(init_type, IrType::DynamicArray { .. }) {
      return Err(CompileError::Generic(format!(
        "`grow` initialiser must be an array, got '{init_type}'"
      )));
    }

    let declared = self.lookup_expr_type(value);
    // Compare against the **initialiser's** own array type, not the target's: for a
    // rectangular grow the initialiser is a slice of rank `r - 1`, so a comparison
    // with the target's spelling never matched and the optional was left unwrapped
    // (its has-value flag was then stored where `ptr` belongs).
    let init_spelling = self.ir_type_to_source_spelling(&init_type);
    let is_optional = TypeInference::is_optional_type(&declared)
      && TypeInference::optional_inner_type(&declared) == init_spelling;
    if is_optional {
      let optional_type = IrType::optional(init_type.clone());
      let optional = self.build_optional_dynamic_array_value(&optional_type, &init_type, value)?;
      // The payload's elements are moved into the target below, so the optional
      // temporary must not be released twice.
      self.take_statement_temp(optional);
      let struct_name = self.ensure_optional_struct(&init_type);
      let present = self
        .builder
        .extract_field(optional, &struct_name, 0, IrType::Bool);
      let present_block = self.builder.create_block("resize.init.present");
      let absent_block = self.builder.create_block("resize.init.absent");
      self.builder.cond_br(present, present_block, absent_block);
      self.builder.position_at(absent_block);
      self.builder.br(done);
      self.builder.position_at(present_block);
      let payload = self
        .builder
        .extract_field(optional, &struct_name, 1, init_type.clone());
      let slot = self.builder.alloca(init_type.clone());
      self.builder.store(payload, slot);
      return Ok(ResizeInitializer::Present {
        slot,
        array_type: init_type,
      });
    }

    let descriptor = self.generate_owned_dynamic_array_value(value, &init_type)?;
    let slot = self.builder.alloca(init_type.clone());
    self.builder.store(descriptor, slot);
    Ok(ResizeInitializer::Present {
      slot,
      array_type: init_type,
    })
  }

  /// Rectangular extents of a literal, outermost first; `None` for a ragged or
  /// fill literal (whose shape comes from context).
  fn literal_array_shape(literal: &ArrayLiteral) -> Option<Vec<u64>> {
    if literal.fill.is_some() {
      return None;
    }
    let mut shape = vec![literal.elements.len() as u64];
    let mut nested: Option<Vec<u64>> = None;
    for element in &literal.elements {
      let Expr::ArrayLiteral(inner) = element else {
        if nested.is_some() {
          return None;
        }
        continue;
      };
      let inner_shape = Self::literal_array_shape(inner)?;
      match &nested {
        Some(existing) if *existing != inner_shape => return None,
        Some(_) => {}
        None => nested = Some(inner_shape),
      }
    }
    if let Some(inner) = nested {
      shape.extend(inner);
    }
    Some(shape)
  }

  /// The IR array type of a grow initialiser.
  ///
  /// A rank-1 target always takes one array layer: a nested literal supplies
  /// elements of a jagged array, not extra dimensions. A rectangular literal
  /// may be built at the rank of its own shape (so a `k == 1` slice can be
  /// written as a rank-`(r-1)` literal); an expression keeps its declared rank.
  /// `[fill N elements with v]` is a rank-1 initialiser.
  fn resize_init_value_type(&mut self, value: &Expr, target: &IrType) -> IrType {
    let (element, target_rank) = match target {
      IrType::DynamicArray { element, rank } => ((**element).clone(), *rank),
      other => ice!("a resize target must be a dynamic array, got '{other}'"),
    };
    if let Expr::ArrayLiteral(literal) = value {
      let rank = if target_rank == 1 {
        1
      } else {
        match Self::literal_array_shape(literal) {
          Some(shape) => shape.len() as u64,
          None => 1,
        }
      };
      return IrType::dynamic_array(element, rank);
    }
    let declared = self.lookup_expr_type(value);
    if declared.is_empty() || declared == "unknown" {
      return target.clone();
    }
    let inner = if TypeInference::is_optional_type(&declared) {
      TypeInference::optional_inner_type(&declared).to_string()
    } else {
      declared
    };
    let ir_type = self.type_string_to_ir_type(&inner);
    if matches!(ir_type, IrType::DynamicArray { .. }) {
      ir_type
    } else {
      target.clone()
    }
  }

  /// Rank-1 `grow`: append `n` elements, reallocating amortised when the
  /// capacity is exhausted.
  fn emit_rank_one_grow(
    &mut self,
    target: &ResizeTarget,
    element: &IrType,
    amount: &Expr,
    value: &Expr,
    amount_from_value: bool,
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let descriptor = target.descriptor;
    let array_type = target.array_type.clone();
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot grow an array with non-positive element size {element_size}");
    }
    let element_size_u64 = self.builder.const_uint(IrType::U64, element_size as u64);

    let zero = self.builder.const_uint(IrType::U64, 0);
    let done = self.builder.create_block("grow.done");
    let body = self.builder.create_block("grow.body");

    // Value form (`grow xs by <array>`): the value is evaluated **first**, exactly
    // once, and its own element count is the amount (LDP-0003 §2.1.8).
    let mut preinit = None;
    let n = if amount_from_value {
      let (slot, init_type) = match self.resize_initializer(value, &array_type, location, done)? {
        ResizeInitializer::Skip => {
          self.builder.br(done);
          self.builder.position_at(done);
          return Ok(());
        }
        ResizeInitializer::Present { slot, array_type } => (slot, array_type),
      };
      match &init_type {
        IrType::DynamicArray { rank: 1, .. } => {}
        other => {
          return Err(CompileError::Generic(format!(
            "a rank-1 grow needs a rank-1 value, got '{other}'"
          )));
        }
      }
      preinit = Some((slot, init_type));
      self.load_descriptor_word(slot, 1, "count", IrType::U64)
    } else {
      self.generate_resize_amount(amount, location)?
    };

    let is_zero = self.builder.eq(n, zero);
    self.builder.cond_br(is_zero, done, body);
    self.builder.position_at(body);

    let (init_slot, init_type) = match preinit {
      Some(pair) => pair,
      None => match self.resize_initializer(value, &array_type, location, done)? {
        ResizeInitializer::Skip => {
          self.builder.br(done);
          self.builder.position_at(done);
          return Ok(());
        }
        ResizeInitializer::Present { slot, array_type } => (slot, array_type),
      },
    };
    let init_rank = match &init_type {
      IrType::DynamicArray { rank, .. } => *rank,
      other => {
        return Err(CompileError::Generic(format!(
          "a rank-1 grow needs a rank-1 initialiser, got '{other}'"
        )));
      }
    };
    if init_rank != 1 {
      return Err(CompileError::Generic(format!(
        "a rank-1 grow needs a rank-1 initialiser, got rank {init_rank}"
      )));
    }

    let init_ptr = self.load_descriptor_word(init_slot, 1, "ptr", IrType::raw_ptr());
    if !amount_from_value {
      let init_count = self.load_descriptor_word(init_slot, 1, "count", IrType::U64);
      let counts_match = self.builder.eq(init_count, n);
      self.builder.fail_unless_parts(
        counts_match,
        vec![
          crate::ir::RenderPart::Text(format!(
            "ERROR at {}:{}:{}: the `grow` initialiser has ",
            location.source_file, location.line, location.col
          )),
          crate::ir::RenderPart::Value(init_count),
          crate::ir::RenderPart::Text(" elements, but this grow needs ".to_string()),
          crate::ir::RenderPart::Value(n),
          crate::ir::RenderPart::Text(" (LDP-0003 §2.1.8)".to_string()),
        ],
      );
    }

    let old_ptr = self.load_descriptor_word(descriptor, 1, "ptr", IrType::raw_ptr());
    let old_count = self.load_descriptor_word(descriptor, 1, "count", IrType::U64);
    let old_capacity = self.load_descriptor_word(descriptor, 1, "capacity", IrType::U64);
    let new_count = self.builder.checked_add(
      old_count,
      n,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    // The survivor destination offset is shared by the in-place and the
    // reallocating path, so it must dominate both branches.
    let old_offset = self.element_byte_offset(old_count, element_size);

    let fits = self.builder.le(new_count, old_capacity);
    let in_place = self.builder.create_block("grow.in_place");
    let allocate = self.builder.create_block("grow.allocate");
    let commit = self.builder.create_block("grow.commit");
    self.builder.cond_br(fits, in_place, allocate);

    self.builder.position_at(in_place);
    let destination = self.builder.add(old_ptr, old_offset, IrType::raw_ptr());
    self.emit_element_copy_loop(init_ptr, destination, n, element, "grow.in_place.copy")?;
    self.store_descriptor_count(descriptor, 1, new_count);
    self.builder.br(commit);

    self.builder.position_at(allocate);
    let two = self.builder.const_uint(IrType::U64, 2);
    let doubled = self.builder.checked_mul(
      old_capacity,
      two,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let new_capacity = self.select_u64(doubled, new_count, "grow.capacity");
    let bytes = self.builder.checked_mul(
      new_capacity,
      element_size_u64,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let new_ptr = self.emit_checked_alloc(bytes, "resizing an array", location)?;
    self.emit_element_copy_loop(old_ptr, new_ptr, old_count, element, "grow.move.survivors")?;
    let added_destination = self.builder.add(new_ptr, old_offset, IrType::raw_ptr());
    self.emit_element_copy_loop(init_ptr, added_destination, n, element, "grow.move.added")?;
    // Survivors have moved; the old buffer owns nothing any more.
    self.builder.destroy(descriptor, array_type.clone());
    self.store_descriptor_pointer(descriptor, 1, new_ptr);
    let capacity_offset = Self::descriptor_field_offset(1, "capacity");
    let capacity_address = self.add_descriptor_offset(descriptor, capacity_offset);
    self.builder.store(new_capacity, capacity_address);
    self.store_descriptor_count(descriptor, 1, new_count);
    self.builder.br(commit);

    self.builder.position_at(commit);
    // The initialiser's elements moved out, so its buffer is now empty.
    self.builder.destroy(init_slot, init_type);
    self.builder.br(done);
    self.builder.position_at(done);
    Ok(())
  }

  /// Rank-1 `shrink`: drop the last `n` elements, destroying them exactly once.
  fn emit_rank_one_shrink(
    &mut self,
    target: &ResizeTarget,
    element: &IrType,
    amount: &Expr,
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let descriptor = target.descriptor;
    let n = self.generate_resize_amount(amount, location)?;
    let zero = self.builder.const_uint(IrType::U64, 0);
    let is_zero = self.builder.eq(n, zero);
    let done = self.builder.create_block("shrink.done");
    let body = self.builder.create_block("shrink.body");
    self.builder.cond_br(is_zero, done, body);
    self.builder.position_at(body);

    let count = self.load_descriptor_word(descriptor, 1, "count", IrType::U64);
    let fits = self.builder.le(n, count);
    self.builder.fail_unless_parts(
      fits,
      vec![
        crate::ir::RenderPart::Text(format!(
          "ERROR at {}:{}:{}: cannot shrink by ",
          location.source_file, location.line, location.col
        )),
        crate::ir::RenderPart::Value(n),
        crate::ir::RenderPart::Text("; the array has ".to_string()),
        crate::ir::RenderPart::Value(count),
        crate::ir::RenderPart::Text(" elements (LDP-0003 §2.1.8)".to_string()),
      ],
    );

    if self.type_owns_heap_data(element) {
      let element_size = self.ir_type_size(element);
      let start_index = self.builder.checked_sub(
        count,
        n,
        IrType::U64,
        location.source_file.clone(),
        location.line as i64,
        location.col as i64,
      );
      let start_offset = self.element_byte_offset(start_index, element_size);
      let old_ptr = self.load_descriptor_word(descriptor, 1, "ptr", IrType::raw_ptr());
      let start = self.builder.add(old_ptr, start_offset, IrType::raw_ptr());
      self.emit_element_destroy_loop_at(start, n, element, "shrink.destroy")?;
    }
    let new_count = self.builder.checked_sub(
      count,
      n,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    self.store_descriptor_count(descriptor, 1, new_count);
    self.builder.br(done);
    self.builder.position_at(done);
    Ok(())
  }

  /// Rectangular `grow dimension d of m by k` (LDP-0003 §2.1.8).
  ///
  /// The buffer is rebuilt compact: survivors move to their new row-major
  /// indices, the added block is moved in, and the old buffer is released after
  /// the transfer. A zero-slot added block (another extent is zero) changes the
  /// shape only, without evaluating the initialiser.
  #[allow(clippy::too_many_arguments)]
  fn emit_rectangular_grow(
    &mut self,
    target: &ResizeTarget,
    element: &IrType,
    rank: u64,
    dimension: u64,
    amount: &Expr,
    value: &Expr,
    amount_from_value: bool,
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let descriptor = target.descriptor;
    let array_type = target.array_type.clone();
    let dimension_index = (dimension - 1) as usize;

    let zero = self.builder.const_uint(IrType::U64, 0);
    let done = self.builder.create_block("rgrow.done");
    let body = self.builder.create_block("rgrow.body");

    // Value form (`grow dimension d of m by <slice>`): the value is evaluated
    // **first** and its shape supplies the added extent — 1 for a rank-(r-1)
    // singleton slice, otherwise its own count along `d` (LDP-0003 §2.1.8).
    let mut preinit = None;
    let added = if amount_from_value {
      let (slot, init_type) = match self.resize_initializer(value, &array_type, location, done)? {
        ResizeInitializer::Skip => {
          self.builder.br(done);
          self.builder.position_at(done);
          return Ok(());
        }
        ResizeInitializer::Present { slot, array_type } => (slot, array_type),
      };
      let init_rank = match &init_type {
        IrType::DynamicArray { rank, .. } => *rank,
        other => {
          return Err(CompileError::Generic(format!(
            "a rectangular grow needs an array value, got '{other}'"
          )));
        }
      };
      let added = if init_rank + 1 == rank {
        self.builder.const_uint(IrType::U64, 1)
      } else if init_rank == rank {
        self.load_descriptor_extent(slot, rank, dimension)
      } else {
        return Err(CompileError::Generic(format!(
          "growing dimension {dimension} of a rank-{rank} array needs a rank-{rank} value \
           or a rank-{} slice, got rank {init_rank}",
          rank - 1
        )));
      };
      preinit = Some((slot, init_type));
      added
    } else {
      self.generate_resize_amount(amount, location)?
    };

    let is_zero = self.builder.eq(added, zero);
    self.builder.cond_br(is_zero, done, body);
    self.builder.position_at(body);

    let old_extents = self.load_descriptor_extents(descriptor, rank);
    let new_extents: Vec<ValueId> = old_extents
      .iter()
      .enumerate()
      .map(|(index, extent)| {
        if index == dimension_index {
          self.builder.checked_add(
            *extent,
            added,
            IrType::U64,
            location.source_file.clone(),
            location.line as i64,
            location.col as i64,
          )
        } else {
          *extent
        }
      })
      .collect();

    let other_extents: Vec<ValueId> = old_extents
      .iter()
      .enumerate()
      .filter(|(index, _)| *index != dimension_index)
      .map(|(_, extent)| *extent)
      .collect();
    let other_product = self.emit_product(&other_extents, location);
    let added_slots = self.builder.checked_mul(
      added,
      other_product,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let added_is_zero = self.builder.eq(added_slots, zero);
    let shape_only = self.builder.create_block("rgrow.shape_only");
    let initialise = self.builder.create_block("rgrow.initialise");
    self.builder.cond_br(added_is_zero, shape_only, initialise);

    self.builder.position_at(shape_only);
    if let Some((slot, ty)) = preinit.clone() {
      self.builder.destroy(slot, ty);
    }
    self.commit_descriptor_extents(descriptor, rank, &new_extents);
    self.builder.br(done);

    self.builder.position_at(initialise);
    let (init_slot, init_type) = match preinit {
      Some(pair) => pair,
      None => match self.resize_initializer(value, &array_type, location, done)? {
        ResizeInitializer::Skip => {
          self.builder.br(done);
          self.builder.position_at(done);
          return Ok(());
        }
        ResizeInitializer::Present { slot, array_type } => (slot, array_type),
      },
    };
    let init_rank = match &init_type {
      IrType::DynamicArray { rank, .. } => *rank,
      other => {
        return Err(CompileError::Generic(format!(
          "a rectangular grow needs an array initialiser, got '{other}'"
        )));
      }
    };
    self.emit_rectangular_grow_shape_check(
      init_slot,
      init_rank,
      rank,
      dimension_index,
      added,
      &old_extents,
      location,
    )?;

    let suffix = self.emit_product(&old_extents[dimension_index + 1..], location);
    let prefix = self.emit_product(&old_extents[..dimension_index], location);
    let block_old = self.builder.checked_mul(
      old_extents[dimension_index],
      suffix,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let block_new = self.builder.checked_mul(
      new_extents[dimension_index],
      suffix,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let added_per_block = self.builder.checked_mul(
      added,
      suffix,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );

    let old_ptr = self.load_descriptor_word(descriptor, rank, "ptr", IrType::raw_ptr());
    let new_product = self.emit_product(&new_extents, location);
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot grow an array with non-positive element size {element_size}");
    }
    let element_size_u64 = self.builder.const_uint(IrType::U64, element_size as u64);
    let bytes = self.builder.checked_mul(
      new_product,
      element_size_u64,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let new_ptr = self.emit_checked_alloc(bytes, "resizing an array", location)?;

    self.emit_block_element_copy(
      old_ptr,
      new_ptr,
      prefix,
      block_old,
      block_new,
      zero,
      block_old,
      element,
      "rgrow.survivors",
    )?;
    let init_ptr = self.load_descriptor_word(init_slot, init_rank, "ptr", IrType::raw_ptr());
    self.emit_block_element_copy(
      init_ptr,
      new_ptr,
      prefix,
      added_per_block,
      block_new,
      block_old,
      added_per_block,
      element,
      "rgrow.added",
    )?;

    self.builder.destroy(descriptor, array_type.clone());
    self.store_descriptor_pointer(descriptor, rank, new_ptr);
    self.commit_descriptor_extents(descriptor, rank, &new_extents);
    self.builder.destroy(init_slot, init_type);
    self.builder.br(done);
    self.builder.position_at(done);
    Ok(())
  }

  /// Rectangular `shrink dimension d of m by k`.
  #[allow(clippy::too_many_arguments)]
  fn emit_rectangular_shrink(
    &mut self,
    target: &ResizeTarget,
    element: &IrType,
    rank: u64,
    dimension: u64,
    amount: &Expr,
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let descriptor = target.descriptor;
    let array_type = target.array_type.clone();
    let dimension_index = (dimension - 1) as usize;
    let removed = self.generate_resize_amount(amount, location)?;
    let zero = self.builder.const_uint(IrType::U64, 0);
    let is_zero = self.builder.eq(removed, zero);
    let done = self.builder.create_block("rshrink.done");
    let body = self.builder.create_block("rshrink.body");
    self.builder.cond_br(is_zero, done, body);
    self.builder.position_at(body);

    let old_extents = self.load_descriptor_extents(descriptor, rank);
    let old_dimension = old_extents[dimension_index];
    let fits = self.builder.le(removed, old_dimension);
    self.builder.fail_unless_parts(
      fits,
      vec![
        crate::ir::RenderPart::Text(format!(
          "ERROR at {}:{}:{}: cannot shrink dimension {dimension} by ",
          location.source_file, location.line, location.col
        )),
        crate::ir::RenderPart::Value(removed),
        crate::ir::RenderPart::Text("; the extent is ".to_string()),
        crate::ir::RenderPart::Value(old_dimension),
        crate::ir::RenderPart::Text(" (LDP-0003 §2.1.8)".to_string()),
      ],
    );

    let new_extents: Vec<ValueId> = old_extents
      .iter()
      .enumerate()
      .map(|(index, extent)| {
        if index == dimension_index {
          self.builder.checked_sub(
            *extent,
            removed,
            IrType::U64,
            location.source_file.clone(),
            location.line as i64,
            location.col as i64,
          )
        } else {
          *extent
        }
      })
      .collect();
    let old_product = self.emit_product(&old_extents, location);
    let suffix = self.emit_product(&old_extents[dimension_index + 1..], location);
    let prefix = self.emit_product(&old_extents[..dimension_index], location);
    let block_old = self.builder.checked_mul(
      old_dimension,
      suffix,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let block_new = self.builder.checked_mul(
      new_extents[dimension_index],
      suffix,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let new_product = self.emit_product(&new_extents, location);
    let new_is_empty = self.builder.eq(new_product, zero);
    let empty = self.builder.create_block("rshrink.empty");
    let rebuild = self.builder.create_block("rshrink.rebuild");
    self.builder.cond_br(new_is_empty, empty, rebuild);

    self.builder.position_at(empty);
    let old_ptr = self.load_descriptor_word(descriptor, rank, "ptr", IrType::raw_ptr());
    if self.type_owns_heap_data(element) {
      self.emit_element_destroy_loop_at(old_ptr, old_product, element, "rshrink.destroy_all")?;
    }
    self.builder.destroy(descriptor, array_type.clone());
    self.commit_descriptor_extents(descriptor, rank, &new_extents);
    self.builder.br(done);

    self.builder.position_at(rebuild);
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot shrink an array with non-positive element size {element_size}");
    }
    let element_size_u64 = self.builder.const_uint(IrType::U64, element_size as u64);
    let bytes = self.builder.checked_mul(
      new_product,
      element_size_u64,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let new_ptr = self.emit_checked_alloc(bytes, "resizing an array", location)?;
    let old_ptr = self.load_descriptor_word(descriptor, rank, "ptr", IrType::raw_ptr());

    self.emit_block_element_copy(
      old_ptr,
      new_ptr,
      prefix,
      block_old,
      block_new,
      zero,
      block_new,
      element,
      "rshrink.survivors",
    )?;
    if self.type_owns_heap_data(element) {
      self.emit_block_element_destroy(
        old_ptr,
        prefix,
        block_old,
        block_new,
        removed,
        suffix,
        element,
        location,
        "rshrink.removed",
      )?;
    }
    self.builder.destroy(descriptor, array_type.clone());
    self.store_descriptor_pointer(descriptor, rank, new_ptr);
    self.commit_descriptor_extents(descriptor, rank, &new_extents);
    self.builder.br(done);
    self.builder.position_at(done);
    Ok(())
  }

  /// Check a rectangular grow initialiser against the added block's shape.
  #[allow(clippy::too_many_arguments)]
  fn emit_rectangular_grow_shape_check(
    &mut self,
    init_descriptor: ValueId,
    init_rank: u64,
    rank: u64,
    dimension_index: usize,
    added: ValueId,
    old_extents: &[ValueId],
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let one = self.builder.const_uint(IrType::U64, 1);
    if init_rank == rank {
      for (index, old_extent) in old_extents.iter().enumerate() {
        let expected = if index == dimension_index {
          added
        } else {
          *old_extent
        };
        let actual = self.load_descriptor_extent(init_descriptor, init_rank, index as u64 + 1);
        self.emit_extent_check(actual, expected, index as u64 + 1, location);
      }
      return Ok(());
    }
    if init_rank + 1 == rank {
      let added_is_one = self.builder.eq(added, one);
      self.builder.fail_unless_parts(
        added_is_one,
        vec![crate::ir::RenderPart::Text(format!(
          "ERROR at {}:{}:{}: a rank-{init_rank} slice initialiser needs `by 1` for a \
           rank-{rank} grow (LDP-0003 §2.1.8)",
          location.source_file, location.line, location.col
        ))],
      );
      let mut init_extent = 1;
      for target_dimension in 1..=rank {
        if target_dimension as usize - 1 == dimension_index {
          continue;
        }
        let actual = self.load_descriptor_extent(init_descriptor, init_rank, init_extent);
        self.emit_extent_check(
          actual,
          old_extents[target_dimension as usize - 1],
          target_dimension,
          location,
        );
        init_extent += 1;
      }
      return Ok(());
    }
    Err(CompileError::Generic(format!(
      "the initialiser for growing dimension {} must be rank {rank} or a rank-{} slice, \
       got rank {init_rank}",
      dimension_index + 1,
      rank - 1
    )))
  }

  /// Abort unless an initialiser extent matches the required one.
  fn emit_extent_check(
    &mut self,
    actual: ValueId,
    expected: ValueId,
    dimension: u64,
    location: &SourceLocation,
  ) {
    let matches = self.builder.eq(actual, expected);
    self.builder.fail_unless_parts(
      matches,
      vec![
        crate::ir::RenderPart::Text(format!(
          "ERROR at {}:{}:{}: the initialiser's extent along dimension {dimension} is ",
          location.source_file, location.line, location.col
        )),
        crate::ir::RenderPart::Value(actual),
        crate::ir::RenderPart::Text(", but the new block needs ".to_string()),
        crate::ir::RenderPart::Value(expected),
        crate::ir::RenderPart::Text(" (LDP-0003 §2.1.8)".to_string()),
      ],
    );
  }

  /// Move `count` elements from `source` to `destination`.
  ///
  /// A typed load and store relocates the element representation without
  /// running destructors, which is what "survivors move" means: an owning
  /// element's buffers transfer instead of being copied or freed.
  fn emit_element_copy_loop(
    &mut self,
    source: ValueId,
    destination: ValueId,
    count: ValueId,
    element: &IrType,
    label: &str,
  ) -> CompileResult<()> {
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot move elements of '{element}': size {element_size} is not positive");
    }
    let stride = self.builder.const_int(IrType::I64, element_size);
    self.emit_count_loop(count, label, move |this, index| {
      let offset = this.builder.mul(index, stride, IrType::I64);
      let src = this.builder.add(source, offset, IrType::raw_ptr());
      let dst = this.builder.add(destination, offset, IrType::raw_ptr());
      let value = this.builder.load(src, (*element).clone());
      this.builder.store(value, dst);
      Ok(())
    })
  }

  /// Destroy `count` elements starting at `base`, recursing through an owning
  /// element type exactly once.
  fn emit_element_destroy_loop_at(
    &mut self,
    base: ValueId,
    count: ValueId,
    element: &IrType,
    label: &str,
  ) -> CompileResult<()> {
    self.emit_element_destroy_range(base, count, element, label);
    Ok(())
  }

  /// Destroy `count` elements starting at `base`, accepting either a `u64` or an
  /// `i64` count.
  ///
  /// Used both by the resize paths (a `u64` element count) and by the
  /// allocation-failure cleanup (an `i64` progress counter).
  fn emit_element_destroy_range(
    &mut self,
    base: ValueId,
    count: ValueId,
    element: &IrType,
    label: &str,
  ) {
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot destroy elements of '{element}': size {element_size} is not positive");
    }
    let count = if matches!(self.get_value_type(count), IrType::I64) {
      count
    } else {
      self.builder.bitcast(count, IrType::I64)
    };
    let stride = self.builder.const_int(IrType::I64, element_size);
    let counter = self.builder.alloca(IrType::I64);
    let zero = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    self.builder.store(zero, counter);
    let condition = self.builder.create_block(format!("{label}.cond"));
    let body = self.builder.create_block(format!("{label}.body"));
    let exit = self.builder.create_block(format!("{label}.exit"));
    self.builder.br(condition);
    self.builder.position_at(condition);
    let index = self.builder.load(counter, IrType::I64);
    let more = self.builder.lt(index, count);
    self.builder.cond_br(more, body, exit);
    self.builder.position_at(body);
    let index = self.builder.load(counter, IrType::I64);
    let offset = self.builder.mul(index, stride, IrType::I64);
    let address = self.builder.add(base, offset, IrType::raw_ptr());
    if matches!(element, IrType::DynamicArray { .. }) {
      self.emit_dynamic_array_destroy(address, element.clone());
    } else if matches!(element, IrType::Lexicon { .. }) {
      self.builder.destroy(address, element.clone());
    } else {
      let value = self.builder.load(address, element.clone());
      self.builder.destroy(value, element.clone());
    }
    let index = self.builder.load(counter, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, counter);
    self.builder.br(condition);
    self.builder.position_at(exit);
  }

  /// Copy elements block by block: `count_per_block` elements from
  /// `source + block*source_stride` to
  /// `destination + block*destination_stride + destination_bias` (element
  /// counts; the byte scaling happens in the loop).
  #[allow(clippy::too_many_arguments)]
  fn emit_block_element_copy(
    &mut self,
    source: ValueId,
    destination: ValueId,
    blocks: ValueId,
    source_stride: ValueId,
    destination_stride: ValueId,
    destination_bias: ValueId,
    count_per_block: ValueId,
    element: &IrType,
    label: &str,
  ) -> CompileResult<()> {
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot move elements of '{element}': size {element_size} is not positive");
    }
    let size = self.builder.const_int(IrType::I64, element_size);
    let source_stride = self.builder.bitcast(source_stride, IrType::I64);
    let destination_stride = self.builder.bitcast(destination_stride, IrType::I64);
    let destination_bias = self.builder.bitcast(destination_bias, IrType::I64);
    // A zero element count per block means every iteration would copy nothing.
    // Skipping the loop also keeps a null source out of the byte-offset
    // arithmetic: a zero-product array has a null `ptr`, and `ptr + 0` is not a
    // valid pointer operation (LDP-0003 §2.1.7).
    let empty = self.builder.const_uint(IrType::U64, 0);
    let copy_is_empty = self.builder.eq(count_per_block, empty);
    let copy_block = self.builder.create_block(format!("{label}.copy"));
    let copy_done = self.builder.create_block(format!("{label}.copy.done"));
    self.builder.cond_br(copy_is_empty, copy_done, copy_block);
    self.builder.position_at(copy_block);
    self.emit_count_loop(blocks, label, move |this, block| {
      let source_elements = this.builder.mul(block, source_stride, IrType::I64);
      let destination_elements = this.builder.mul(block, destination_stride, IrType::I64);
      let destination_elements =
        this
          .builder
          .add(destination_elements, destination_bias, IrType::I64);
      let source_bytes = this.builder.mul(source_elements, size, IrType::I64);
      let destination_bytes = this.builder.mul(destination_elements, size, IrType::I64);
      let source_base = this.builder.add(source, source_bytes, IrType::raw_ptr());
      let destination_base = this
        .builder
        .add(destination, destination_bytes, IrType::raw_ptr());
      this.emit_element_copy_loop(
        source_base,
        destination_base,
        count_per_block,
        element,
        &format!("{label}.elements"),
      )
    })?;
    self.builder.br(copy_done);
    self.builder.position_at(copy_done);
    Ok(())
  }

  /// Destroy removed elements block by block: `count_per_block` elements at
  /// `base + block*source_stride + bias` (element counts).
  #[allow(clippy::too_many_arguments)]
  fn emit_block_element_destroy(
    &mut self,
    base: ValueId,
    blocks: ValueId,
    source_stride: ValueId,
    bias: ValueId,
    removed: ValueId,
    suffix: ValueId,
    element: &IrType,
    location: &SourceLocation,
    label: &str,
  ) -> CompileResult<()> {
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot destroy elements of '{element}': size {element_size} is not positive");
    }
    let size = self.builder.const_int(IrType::I64, element_size);
    let source_stride = self.builder.bitcast(source_stride, IrType::I64);
    let bias = self.builder.bitcast(bias, IrType::I64);
    let removed_per_block = self.builder.checked_mul(
      removed,
      suffix,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    // As in `emit_block_element_copy`: a zero count per block destroys nothing,
    // and a zero-product origin has no payload to address (LDP-0003 §2.1.7).
    let empty = self.builder.const_uint(IrType::U64, 0);
    let destroy_is_empty = self.builder.eq(removed_per_block, empty);
    let destroy_block = self.builder.create_block(format!("{label}.destroy"));
    let destroy_done = self.builder.create_block(format!("{label}.destroy.done"));
    self
      .builder
      .cond_br(destroy_is_empty, destroy_done, destroy_block);
    self.builder.position_at(destroy_block);
    self.emit_count_loop(blocks, label, move |this, block| {
      let elements = this.builder.mul(block, source_stride, IrType::I64);
      let elements = this.builder.add(elements, bias, IrType::I64);
      let bytes = this.builder.mul(elements, size, IrType::I64);
      let start = this.builder.add(base, bytes, IrType::raw_ptr());
      this.emit_element_destroy_loop_at(
        start,
        removed_per_block,
        element,
        &format!("{label}.elements"),
      )
    })?;
    self.builder.br(destroy_done);
    self.builder.position_at(destroy_done);
    Ok(())
  }

  /// A counted loop over `0..count` (`count` is u64); `body` receives the
  /// 0-based index as i64.
  fn emit_count_loop<F>(&mut self, count: ValueId, label: &str, mut body: F) -> CompileResult<()>
  where
    F: FnMut(&mut Self, ValueId) -> CompileResult<()>,
  {
    let count = self.builder.bitcast(count, IrType::I64);
    let counter = self.builder.alloca(IrType::I64);
    let zero = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    self.builder.store(zero, counter);
    let condition = self.builder.create_block(format!("{label}.cond"));
    let body_block = self.builder.create_block(format!("{label}.body"));
    let exit = self.builder.create_block(format!("{label}.exit"));
    self.builder.br(condition);
    self.builder.position_at(condition);
    let index = self.builder.load(counter, IrType::I64);
    let more = self.builder.lt(index, count);
    self.builder.cond_br(more, body_block, exit);
    self.builder.position_at(body_block);
    let index = self.builder.load(counter, IrType::I64);
    body(self, index)?;
    let index = self.builder.load(counter, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, counter);
    self.builder.br(condition);
    self.builder.position_at(exit);
    Ok(())
  }

  /// Choose the larger of two u64 values by branching through a slot.
  fn select_u64(&mut self, lhs: ValueId, rhs: ValueId, label: &str) -> ValueId {
    let slot = self.builder.alloca(IrType::U64);
    let use_lhs = self.builder.ge(lhs, rhs);
    let then_block = self.builder.create_block(format!("{label}.lhs"));
    let else_block = self.builder.create_block(format!("{label}.rhs"));
    let merge = self.builder.create_block(format!("{label}.merge"));
    self.builder.cond_br(use_lhs, then_block, else_block);
    self.builder.position_at(then_block);
    self.builder.store(lhs, slot);
    self.builder.br(merge);
    self.builder.position_at(else_block);
    self.builder.store(rhs, slot);
    self.builder.br(merge);
    self.builder.position_at(merge);
    self.builder.load(slot, IrType::U64)
  }

  /// Allocate `bytes` on the heap and abort before the target is touched when
  /// the allocator reports failure (LDP-0003 §2.1.8). `operation` completes the
  /// diagnostic ("allocation failed while …").
  fn emit_checked_alloc(
    &mut self,
    bytes: ValueId,
    operation: &str,
    location: &SourceLocation,
  ) -> CompileResult<ValueId> {
    self.emit_checked_alloc_at(
      bytes,
      operation,
      Some(location.source_file.clone()),
      location.line as i64,
      location.col as i64,
      &[],
    )
  }

  /// [`Self::emit_checked_alloc`] with an explicit diagnostic location and an
  /// optional cleanup chain for a partially built copy.
  ///
  /// `cleanup` names the enclosing partial copies, outermost first. On failure
  /// they are released innermost-first before the abort, so a nested copy leaves
  /// no partly owned buffer behind (LDP-0003 Z3.17).
  fn emit_checked_alloc_at(
    &mut self,
    bytes: ValueId,
    operation: &str,
    file: Option<String>,
    line: i64,
    col: i64,
    cleanup: &[CopyCleanup],
  ) -> CompileResult<ValueId> {
    if !self.builder.module().has_extern_func("__lale_malloc_u64") {
      return Err(CompileError::Generic(
        "`__lale_malloc_u64` is not declared, so this allocation cannot be made".to_string(),
      ));
    }
    let allocation = self
      .builder
      .call_named("__lale_malloc_u64", vec![bytes], IrType::raw_ptr());
    let address = self.builder.bitcast(allocation, IrType::U64);
    let zero = self.builder.const_uint(IrType::U64, 0);
    let non_null = self.builder.ne(address, zero);
    if cleanup.is_empty() {
      self.builder.fail_unless(
        non_null,
        format!("allocation failed while {operation}"),
        file.unwrap_or_default(),
        line,
        col,
      );
      return Ok(allocation);
    }
    let failed = self.builder.create_block("alloc.failed");
    let done = self.builder.create_block("alloc.ok");
    self.builder.cond_br(non_null, done, failed);
    self.builder.position_at(failed);
    for frame in cleanup.iter().rev() {
      self.emit_partial_copy_cleanup(frame);
    }
    // The condition is known false on this path; the instruction renders the
    // diagnostic and aborts.
    self.builder.fail_unless(
      non_null,
      format!("allocation failed while {operation}"),
      file.unwrap_or_default(),
      line,
      col,
    );
    // Unreachable, but the block needs a terminator so the CFG stays well formed.
    self.builder.br(done);
    self.builder.position_at(done);
    Ok(allocation)
  }

  /// Release one partially built copy: destroy the members already stored, then
  /// free the payload.
  fn emit_partial_copy_cleanup(&mut self, frame: &CopyCleanup) {
    match frame {
      CopyCleanup::Elements {
        payload,
        count,
        element,
        payload_is_stack,
      } => {
        self.emit_element_destroy_range(*payload, *count, element, "alloc.cleanup");
        if *payload_is_stack {
          // The frame owns the slot; the enclosing frame cleanup reclaims it.
          return;
        }
        if !self.builder.module().has_extern_func("__lale_free_pointer") {
          ice!(
            "`__lale_free_pointer` is not declared, so a failed copy cannot release its partial \
             payload"
          );
        }
        self
          .builder
          .call_void_named("__lale_free_pointer", vec![*payload]);
      }
      CopyCleanup::Value { value, ty } => self.emit_register_value_release(*value, ty),
    }
  }

  /// Release an in-register owning value that a failed copy had already built.
  ///
  /// This mirrors the scope-exit split: `text` / `binary` bytes have their own
  /// pass, and the dynamic-array destructor must not walk the same bytes a
  /// second time (T-040). An owning value that reaches a cleanup frame is
  /// always fully built — the copy only records it after success — so releasing
  /// it cannot free a partial buffer.
  fn emit_register_value_release(&mut self, value: ValueId, ty: &IrType) {
    if !self.type_owns_dynamic_array(ty) {
      let slot = self.builder.alloca(ty.clone());
      self.builder.store(value, slot);
      self.emit_owned_text_destroy(slot, ty);
    }
    self.emit_register_value_destroy(value, ty);
  }

  /// The byte offset of `index` elements, as i64.
  fn element_byte_offset(&mut self, index: ValueId, element_size: i64) -> ValueId {
    let size = self.builder.const_int(IrType::I64, element_size);
    let index = self.builder.bitcast(index, IrType::I64);
    self.builder.mul(index, size, IrType::I64)
  }

  /// Product of runtime u64 extents, starting at 1.
  ///
  /// A zero extent anywhere makes the count zero without multiplying the
  /// extents before it: a later zero must not be preceded by a spurious
  /// overflow failure (LDP-0003 §2.1.3, Z4.04).
  fn emit_product(&mut self, extents: &[ValueId], location: &SourceLocation) -> ValueId {
    self.emit_product_reported(
      extents,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    )
  }

  /// `emit_product` for a caller with no source location to attribute.
  fn emit_product_reported(
    &mut self,
    extents: &[ValueId],
    source_file: String,
    line: i64,
    col: i64,
  ) -> ValueId {
    if extents.is_empty() {
      return self.builder.const_uint(IrType::U64, 1);
    }
    if let [only] = extents {
      return *only;
    }

    let zero = self.builder.const_uint(IrType::U64, 0);
    let mut any_zero = self.builder.const_bool(false);
    for extent in extents {
      let is_zero = self.builder.eq(*extent, zero);
      any_zero = self.builder.or(any_zero, is_zero);
    }

    let slot = self.builder.alloca_named(IrType::U64, "extent.product");
    let zero_block = self.builder.create_block("extent.product.zero");
    let product_block = self.builder.create_block("extent.product.mul");
    let merge_block = self.builder.create_block("extent.product.done");
    self.builder.cond_br(any_zero, zero_block, product_block);

    self.builder.position_at(zero_block);
    let zero_value = self.builder.const_uint(IrType::U64, 0);
    self.builder.store(zero_value, slot);
    self.builder.br(merge_block);

    self.builder.position_at(product_block);
    let mut product = self.builder.const_uint(IrType::U64, 1);
    for extent in extents {
      product = self.builder.checked_mul(
        product,
        *extent,
        IrType::U64,
        source_file.clone(),
        line,
        col,
      );
    }
    self.builder.store(product, slot);
    self.builder.br(merge_block);

    self.builder.position_at(merge_block);
    self.builder.load(slot, IrType::U64)
  }

  /// Offset of a named descriptor field.
  fn descriptor_field_offset(rank: u64, name: &str) -> u64 {
    let fields = match crate::ir::dynamic_array_descriptor_fields(rank) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank {rank}"),
    };
    match fields.iter().find(|field| field.name == name) {
      Some(field) => field.offset,
      None => ice!("rank-{rank} descriptor has no '{name}' field"),
    }
  }

  /// Load a named descriptor word.
  fn load_descriptor_word(
    &mut self,
    descriptor: ValueId,
    rank: u64,
    name: &str,
    ty: IrType,
  ) -> ValueId {
    let offset = Self::descriptor_field_offset(rank, name);
    let address = self.add_descriptor_offset(descriptor, offset);
    self.builder.load(address, ty)
  }

  /// Load the extent word of dimension `dimension` (1-based).
  fn load_descriptor_extent(&mut self, descriptor: ValueId, rank: u64, dimension: u64) -> ValueId {
    let name = if rank == 1 {
      "count".to_string()
    } else {
      format!("count_{dimension}")
    };
    self.load_descriptor_word(descriptor, rank, &name, IrType::U64)
  }

  /// Load every extent of a descriptor, in dimension order.
  fn load_descriptor_extents(&mut self, descriptor: ValueId, rank: u64) -> Vec<ValueId> {
    (1..=rank)
      .map(|dimension| self.load_descriptor_extent(descriptor, rank, dimension))
      .collect()
  }

  /// Store the `ptr` word of a descriptor.
  fn store_descriptor_pointer(&mut self, descriptor: ValueId, rank: u64, pointer: ValueId) {
    let offset = Self::descriptor_field_offset(rank, "ptr");
    let address = self.add_descriptor_offset(descriptor, offset);
    self.builder.store(pointer, address);
  }

  /// Store the live count of a rank-1 descriptor.
  fn store_descriptor_count(&mut self, descriptor: ValueId, rank: u64, count: ValueId) {
    let name = if rank == 1 {
      "count".to_string()
    } else {
      "count_1".to_string()
    };
    let offset = Self::descriptor_field_offset(rank, &name);
    let address = self.add_descriptor_offset(descriptor, offset);
    self.builder.store(count, address);
  }

  /// Store a descriptor's rank and extent words, leaving `ptr` alone.
  fn commit_descriptor_extents(&mut self, descriptor: ValueId, rank: u64, extents: &[ValueId]) {
    let rank_word = self.builder.const_uint(IrType::U64, rank);
    let offset = Self::descriptor_field_offset(rank, "rank");
    let address = self.add_descriptor_offset(descriptor, offset);
    self.builder.store(rank_word, address);
    for (index, extent) in extents.iter().enumerate() {
      let name = if rank == 1 {
        "count".to_string()
      } else {
        format!("count_{}", index + 1)
      };
      let offset = Self::descriptor_field_offset(rank, &name);
      let address = self.add_descriptor_offset(descriptor, offset);
      self.builder.store(*extent, address);
    }
  }

  /// Generate code for a compound assignment, returning Result on failure.
  ///
  /// The target is resolved as a storage place through any reference
  /// projections: a reference root is dereferenced to its origin slot, and a
  /// field or element inside the origin is addressed with the target's typed
  /// layout. This covers simple variables, fields, indexed elements, nested
  /// paths, and reference projections uniformly.
  fn try_generate_compound_assign(&mut self, compound: &CompoundAssignStmt) -> CompileResult<()> {
    let target_expr =
      Self::resize_target_expr(&compound.target.node, &compound.indices, &compound.location);
    let (target_addr, target_type) = self.storage_slot_address(&target_expr)?;
    let target_addr = self.ensure_raw_pointer(target_addr);
    match &target_type {
      IrType::DynamicArray { .. } => {
        return Err(CompileError::Generic(
          "compound assignment to a whole sub-array is not implemented yet; assign elements \
           individually (LDP-0003)"
            .to_string(),
        ));
      }
      IrType::Reference { .. }
      | IrType::Optional(_)
      | IrType::Struct { .. }
      | IrType::Lexicon { .. }
      | IrType::Array { .. } => {
        return Err(CompileError::Generic(format!(
          "compound assignment requires a scalar target, got '{target_type}'"
        )));
      }
      _ => {}
    }

    let current_value = self.builder.load(target_addr, target_type.clone());
    let rhs_value =
      self.try_generate_expr_with_resolved_type(&compound.value, Some(&target_type))?;
    self.emit_compound_div_mod_zero_check(compound, rhs_value);

    let new_value = match &compound.operator.node {
      CompoundOp::AddAssign => self.emit_int_add(
        current_value,
        rhs_value,
        target_type.clone(),
        &compound.location,
      ),
      CompoundOp::SubAssign => self.emit_int_sub(
        current_value,
        rhs_value,
        target_type.clone(),
        &compound.location,
      ),
      CompoundOp::MulAssign => self.emit_int_mul(
        current_value,
        rhs_value,
        target_type.clone(),
        &compound.location,
      ),
      CompoundOp::DivAssign => self
        .builder
        .div(current_value, rhs_value, target_type.clone()),
      CompoundOp::ModAssign => self
        .builder
        .rem(current_value, rhs_value, target_type.clone()),
    };
    self.builder.store(new_value, target_addr);
    Ok(())
  }

  /// Emit a runtime zero-check for compound division/modulo assignments.
  fn emit_compound_div_mod_zero_check(&mut self, compound: &CompoundAssignStmt, rhs: ValueId) {
    if matches!(
      compound.operator.node,
      CompoundOp::DivAssign | CompoundOp::ModAssign
    ) {
      let msg = if matches!(compound.operator.node, CompoundOp::DivAssign) {
        "division by zero"
      } else {
        "modulo by zero"
      };
      self.builder.zero_check(
        rhs,
        msg,
        compound.location.source_file.as_str(),
        compound.location.line as i64,
        compound.location.col as i64,
      );
    }
  }

  /// Materialise an imported signature's FFI return contract (LDP-0003 §3.3.2).
  ///
  /// The contract lives on an [`ExternFunc`](crate::ir::ExternFunc) so that code
  /// generation can look it up by name at every call site and so that IR
  /// serialisation preserves it. Only a signature that actually binds a foreign
  /// buffer declares an extern: an ordinary import keeps its historical
  /// behaviour (the call itself resolves by name).
  fn try_generate_fn_signature(&mut self, signature: &FnSignatureStmt) -> CompileResult<()> {
    if !signature.is_import {
      return Ok(());
    }
    let (spec, errors) = crate::ffi::resolve_ffi_return(signature);
    if let Some((message, location)) = errors.first() {
      ice!(
        "invalid FFI return contract on '{}' reached IR generation: {message} ({}:{}) — \
         semantic analysis must reject it first",
        signature.name.node,
        location.source_file,
        location.line
      );
    }
    let Some(spec) = spec else {
      return Ok(());
    };
    if let Some(existing) = self
      .builder
      .module_mut()
      .extern_func_mut(&signature.name.node)
    {
      // A compiler-provided extern (for example `write`) keeps its ABI
      // declaration; the source declaration contributes the return contract.
      // Ignoring it would make a contracted call silently return a bare pointer.
      existing.ffi_return = Some(spec);
      return Ok(());
    }
    let params = signature
      .parameters
      .iter()
      .map(|param| self.type_name_to_ir_type(&param.type_annotation))
      .collect();
    // The foreign symbol returns a bare pointer; the descriptor is built after
    // the call, which is why no marshalling layer exists at the boundary.
    let mut extern_func =
      crate::ir::ExternFunc::new(&signature.name.node, params, IrType::raw_ptr());
    extern_func.ffi_return = Some(spec);
    self.builder.module_mut().add_extern_func(extern_func);
    Ok(())
  }

  /// Generate code for a function definition, returning Result on failure.
  fn try_generate_fn_def(&mut self, fn_def: &FnDefStmt) -> CompileResult<()> {
    let fn_name = fn_def.name.node.clone();

    // The symbol database keys a function's variables by the full-signature
    // mangled qualified name (types and units, T-007), even for a C-ABI export
    // whose IR symbol stays plain (LDP-0003 §3.3).
    let db_fn_name = crate::semantic_analysis::QualifiedFunctionName::from_parameters(
      &fn_name,
      &fn_def.parameters,
    )
    .0;
    // A C-ABI export keeps its plain name: that string is the C symbol the
    // linker must find, with no parameter suffix (LDP-0003 §3.3). Every other
    // function uses the mangled qualified name.
    let ir_fn_name = if fn_def.is_c_abi {
      fn_name.clone()
    } else {
      db_fn_name.clone()
    };

    // Convert return type
    let return_type = match &fn_def.return_type.kind {
      ReturnTypeKind::Nothing => IrType::Void,
      ReturnTypeKind::Type(type_name) => self.type_name_to_ir_type(type_name),
    };

    let linkage = if fn_def.is_export || fn_def.is_c_abi {
      Linkage::Export
    } else {
      Linkage::Internal
    };

    // Backstop for the semantic name-collision check: a C symbol occupies one
    // flat IR name, so it may not meet an existing function in the merged module
    // — including one merged from another module whose diagnostics are not the
    // root module's (LDP-0003 §3.3).
    if fn_def.is_c_abi
      && self
        .builder
        .module()
        .function_by_name(&ir_fn_name)
        .is_some()
    {
      return Err(
        IrGenError::InvalidBuilderState {
          reason: format!(
            "C-ABI export '{}' collides with an existing function of that name in the merged \
             module ({}:{}); C has one flat name space (LDP-0003 §3.3)",
            ir_fn_name, fn_def.location.source_file, fn_def.location.line
          ),
        }
        .into(),
      );
    }

    // A C-ABI export declares a C signature, so every parameter and the return
    // must be C-compatible. Semantic analysis reports this with source locations;
    // this backstop also covers a dependency module, whose diagnostics are not
    // the root module's, so an incompatible symbol is never exported silently
    // (LDP-0003 §3.3, §4.2.5).
    if fn_def.is_c_abi {
      let manager = self
        .symbol_manager
        .ok_or_else(|| IrGenError::InvalidBuilderState {
          reason: format!(
            "C-ABI export '{}' was generated without a symbol manager, so its signature cannot \
             be checked",
            fn_name
          ),
        })?;
      if let ReturnTypeKind::Type(type_name) = &fn_def.return_type.kind {
        let type_str = TypeInference::type_name_to_string(type_name);
        if let Some(problem) =
          crate::semantic_analysis::c_abi::c_abi_type_problem(manager, &type_str)
        {
          return Err(
            IrGenError::InvalidBuilderState {
              reason: format!(
                "the return type of the C-ABI export '{}' is not C-compatible: {problem} ({}:{})",
                fn_name, fn_def.location.source_file, fn_def.location.line
              ),
            }
            .into(),
          );
        }
      }
      for param in &fn_def.parameters {
        let type_str = TypeInference::type_name_to_string(&param.type_annotation);
        if let Some(problem) =
          crate::semantic_analysis::c_abi::c_abi_type_problem(manager, &type_str)
        {
          return Err(
            IrGenError::InvalidBuilderState {
              reason: format!(
                "parameter '{}' of the C-ABI export '{}' is not C-compatible: {problem} ({}:{})",
                param.name.node, fn_name, fn_def.location.source_file, fn_def.location.line
              ),
            }
            .into(),
          );
        }
      }
    }

    // Save the current function context (in case we're inside main)
    let prev_func = self.builder.get_current_func();
    let prev_block = self.builder.get_current_block();
    let prev_function_name = self.current_function.clone();
    let prev_fn_db_name = self.current_fn_db_name.clone();
    let prev_return_type = self.current_return_type.clone();
    let prev_epilogue = self.current_epilogue;
    let prev_return_slot = self.current_return_slot;

    // Set current function name (use simple name for internal tracking)
    self.current_function = Some(fn_name.clone());
    self.current_fn_db_name = Some(db_fn_name);
    self.current_return_type = Some(return_type.clone());

    // Use the plain name for a C-ABI export, the qualified name otherwise
    // (which includes the parameter types for overloading).
    self._start_function(&ir_fn_name, return_type.clone(), linkage);

    // Push new scope for function body
    self.push_scope();

    // Clear str tracking sets for this function
    self.consumed_text_allocas.clear();
    self.transferred_text_data.clear();
    self.borrowed_bindings.clear();
    self.param_names.clear();
    self.on_exit_stmts.clear();

    // Create the shared epilogue block and (for non-void) a return-value slot.
    let epilogue_block = self.builder.create_block("epilogue");
    self.current_epilogue = Some(epilogue_block);
    self.current_return_slot = if matches!(&return_type, IrType::Void) {
      None
    } else {
      let slot = self.builder.alloca(return_type.clone());
      // Exclude the return slot from frame reclamation — it carries the result.
      self.consumed_text_allocas.insert(slot);
      Some(slot)
    };

    // Add parameters. Every parameter is passed by value (LDP-0012 §3.1);
    // `copy` is only a definition-site acknowledgement, not a pass mode.
    //
    //   * A by-value parameter receives an SSA value; `str` and other
    //     aggregates are deep-copied so the callee owns an independent value.
    //   * Primitives and pointers are already cheap bitwise/shallow copies.
    //     Everything is stored into a fresh stack slot like a local.
    //
    // A parameter copy that fails must release the copies already made for the
    // earlier parameters (LDP-0003 Annex B). Caller-owned array descriptors are
    // arguments, not copies, and stay out of the chain.
    let mut parameter_frames: Vec<CopyCleanup> = Vec::new();
    for param in &fn_def.parameters {
      let param_type = self.type_name_to_ir_type(&param.type_annotation);

      // By-value parameter. SSA parameter value from function signature.
      let param_value_id = self
        .builder
        .add_param(&param.name.node, param_type.clone(), None);

      // Deep-copy aggregate parameters (str, struct, enum, optional, aggregate
      // vectors) so the callee owns an independent value; primitives and
      // pointers are already cheap bitwise/shallow copies. A by-value dynamic
      // array parameter already arrives as an owned descriptor: the caller
      // copies an lvalue argument and moves an rvalue one (LDP-0003 §3.1.2,
      // "Passing by value — rvalue moves, lvalue copies"). The same holds for
      // an optional array, whose descriptor the caller hands over inside the
      // optional payload. The callee's frame cleanup releases it exactly once.
      let callee_copies =
        !Self::is_owning_array_parameter(&param_type) && self.type_owns_heap_data(&param_type);
      let bound_value = if Self::is_owning_array_parameter(&param_type) {
        param_value_id
      } else if self.type_owns_heap_data(&param_type) {
        // Every owning aggregate copies through the compiled path so a
        // failing allocation releases its partial work (LDP-0003 Annex B).
        self.emit_owned_value_copy_guarded(param_value_id, &param_type, &parameter_frames)
      } else if Self::needs_deep_copy(&param_type) {
        self.builder.deep_copy(param_value_id, param_type.clone())
      } else {
        param_value_id
      };
      if callee_copies {
        parameter_frames.push(CopyCleanup::Value {
          value: bound_value,
          ty: param_type.clone(),
        });
      }

      // Allocate stack storage for this parameter and store the (possibly
      // copied) incoming value into it.
      let alloc = self.builder.alloca(param_type.clone());
      self.builder.store(bound_value, alloc);

      // In scopes, the "allocation" for the variable is the stack slot pointer.
      self.define_var(param.name.node.clone(), alloc, param_type, None);
    }

    // Loop stack must be clean at function entry — semantic analysis validates all loops
    if !self.loop_stack.is_empty() {
      ice!(
        "Function '{}' has non-empty loop_stack at entry (len={}) — loop IR gen invariant violated",
        fn_name,
        self.loop_stack.len()
      );
    }

    // Set flag before generating function body so variable definitions
    // inside this function are recognized as function-local (not global).
    let was_in_user_function = self.in_user_function;
    self.in_user_function = true;

    // Generate code for function body
    for stmt in &fn_def.body {
      self.try_generate_stmt(stmt)?;
    }

    // If the body didn't already branch somewhere (e.g. an explicit return),
    // fall through to the shared epilogue.
    if !self.builder.is_current_block_terminated() {
      self.builder.br(epilogue_block);
    }

    // Emit the shared epilogue: on-exit statements, frame reclamation, return.
    self.builder.position_at(epilogue_block);
    self.emit_on_exit_stmts()?;
    self.emit_auto_free();
    match return_type {
      IrType::Void => self.builder.ret_void(),
      rt => {
        let slot = self
          .current_return_slot
          .unwrap_or_else(|| ice!("non-void function '{}' has no return slot", fn_name));
        let val = self.builder.load(slot, rt);
        // Free the return slot now that the value has been extracted.
        self
          .builder
          .call_void_named("__lale_free_pointer", vec![slot]);
        self.builder.ret(val);
      }
    }

    // Loop stack must be clean at function exit — all loops must be properly closed
    if !self.loop_stack.is_empty() {
      ice!(
        "Function '{}' has non-empty loop_stack at exit (len={}) — loop IR gen invariant violated",
        fn_name,
        self.loop_stack.len()
      );
    }

    // Pop function scope
    self.pop_scope();

    // Restore previous function context
    self.builder.set_current_func(prev_func);
    self.builder.set_current_block(prev_block);
    self.current_function = prev_function_name;
    self.current_fn_db_name = prev_fn_db_name;
    self.current_return_type = prev_return_type;
    self.current_epilogue = prev_epilogue;
    self.current_return_slot = prev_return_slot;
    self.in_user_function = was_in_user_function;

    // Clear the per-function str-tracking sets now that this function's epilogue
    // has consumed them. `ValueId`s restart at 0 in every function, so a stale id
    // left here would collide with the enclosing function's allocas during its own
    // auto-free pass (e.g. this function's return slot vs. the caller's array-literal
    // temporary, which would then leak).
    self.consumed_text_allocas.clear();
    self.transferred_text_data.clear();
    self.borrowed_bindings.clear();
    self.param_names.clear();
    self.on_exit_stmts.clear();
    Ok(())
  }

  /// Generate code for a statement.
  /// Thin wrapper around `try_generate_stmt` for callers that can't propagate errors.
  fn generate_stmt(&mut self, stmt: &Stmt) {
    Self::unwrap_or_panic(self.try_generate_stmt(stmt), "generate_stmt");
  }

  /// Generate storage for an unsafe declaration (uninitialised storage).
  ///
  /// A scalar declaration needs no instruction: its address is the symbol-table
  /// entry, and the programmer initialises it before reading. A **dynamic array**
  /// is different — the descriptor and its payload have no other source — so the
  /// extent clause becomes storage here and the elements stay uninitialised,
  /// which is exactly what `unsafe decl` requests (LDP-0003 §2.1.11).
  ///
  /// A module-level declaration is static data, so semantic analysis accepts it
  /// only for a zero-product shape; its every descriptor word is therefore a
  /// constant (§2.1.6).
  fn try_generate_unsafe_decl(
    &mut self,
    decl: &crate::ast::definitions::UnsafeDeclStmt,
  ) -> CompileResult<()> {
    let Some(type_annotation) = &decl.type_annotation else {
      return Ok(());
    };
    let ir_type = self.type_name_to_ir_type(type_annotation);
    let (element, rank) = match &ir_type {
      IrType::DynamicArray { element, rank } => ((**element).clone(), *rank),
      _ => return Ok(()),
    };
    if type_annotation.array_dimensions.is_empty() {
      // Semantic analysis requires the extent clause for this form; reaching
      // code generation without one means the shape is unknowable.
      return Err(CompileError::Generic(format!(
        "`unsafe decl` of '{}' has no extent clause to derive its shape from",
        decl.name.node
      )));
    }

    if self.is_module_level_definition(false) {
      let extents = self.constant_extents(&type_annotation.array_dimensions, &decl.location)?;
      let constant = Self::descriptor_constant(rank, &extents)?;
      let storage_name = match (&self.suite_scope_name, &self.module_qualifier) {
        (Some(prefix), _) => format!("{}{}", prefix, decl.name.node),
        (None, Some(qualifier)) => format!("{}.{}", qualifier, decl.name.node),
        (None, None) => decl.name.node.clone(),
      };
      let linkage = if decl.is_export {
        Linkage::Export
      } else {
        Linkage::Internal
      };
      let gid = self
        .builder
        .add_global(&storage_name, ir_type.clone(), linkage);
      self.builder.set_global_init(gid, constant);
      let ptr = self.builder.global_addr(gid);
      self.define_var(decl.name.node.clone(), ptr, ir_type, Some(gid));
      return Ok(());
    }

    let extents = type_annotation
      .array_dimensions
      .iter()
      .map(|extent| self.try_generate_expr_with_resolved_type(extent, Some(&IrType::U64)))
      .collect::<CompileResult<Vec<_>>>()?;
    let allocation = self.builder.alloca_named(ir_type.clone(), &decl.name.node);
    // A declaration inside a loop body reuses one slot, so release whatever a
    // previous iteration left there before overwriting the descriptor.
    self.emit_dynamic_array_destroy(allocation, ir_type.clone());
    self.initialize_dynamic_array_from_extents(
      allocation,
      &element,
      rank,
      &extents,
      &decl.location,
    )?;
    self.define_var(decl.name.node.clone(), allocation, ir_type, None);
    Ok(())
  }

  /// Fold an extent clause's expressions to `u64` constants.
  ///
  /// Semantic analysis has already required the extents of a module-level
  /// declaration to be constant, so a non-constant extent here is an internal
  /// inconsistency rather than a user error.
  fn constant_extents(
    &mut self,
    dimensions: &[Expr],
    location: &SourceLocation,
  ) -> CompileResult<Vec<u64>> {
    let mut extents = Vec::with_capacity(dimensions.len());
    for dimension in dimensions {
      match self.eval_const_typed(dimension, Some(&IrType::U64)) {
        EvalResult::Value(ConstValue::Uint(value)) => extents.push(value),
        EvalResult::Value(ConstValue::Int(value)) if value >= 0 => extents.push(value as u64),
        EvalResult::Value(_) | EvalResult::Unknown | EvalResult::Trap => {
          return Err(CompileError::Generic(format!(
            "extent '{}' is not a constant u64 at {}:{}:{} although semantic analysis \
             accepted it for module-level storage",
            ExpressionAnalyzer::expr_to_string(dimension),
            location.source_file,
            location.line,
            location.col
          )));
        }
      }
    }
    Ok(extents)
  }

  /// Build a static descriptor for a zero-product shape (LDP-0003 §2.1.6).
  ///
  /// The named-field form is what makes the shape expressible: `0 by 5` has no
  /// rows to nest, so an element list cannot carry the second extent. A
  /// zero-product shape owns no payload, so `ptr` is null and every word is a
  /// constant.
  fn descriptor_constant(rank: u64, extents: &[u64]) -> CompileResult<crate::ir::module::Constant> {
    use crate::ir::module::Constant;
    let fields = crate::ir::dynamic_array_descriptor_fields(rank).ok_or_else(|| {
      CompileError::Generic(format!(
        "no dynamic-array descriptor layout for rank {rank}"
      ))
    })?;
    // A zero extent anywhere makes the count zero; it must be seen before any
    // earlier nonzero extents are multiplied (LDP-0003 §2.1.3, Z4.04).
    let count = if extents.contains(&0) {
      0
    } else {
      extents
        .iter()
        .try_fold(1u64, |product, extent| product.checked_mul(*extent))
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "the product of the extents of a rank-{rank} array overflows u64"
          ))
        })?
    };
    let mut words = Vec::with_capacity(fields.len());
    for field in fields {
      let value = match field.name.as_str() {
        "ptr" => Constant::Null,
        "rank" => Constant::Uint(rank),
        "capacity" => Constant::Uint(count),
        name => {
          let dimension = if name == "count" {
            0
          } else {
            let suffix = name.strip_prefix("count_").ok_or_else(|| {
              CompileError::Generic(format!("unexpected descriptor field '{name}'"))
            })?;
            let dimension = suffix
              .parse::<usize>()
              .map_err(|_| CompileError::Generic(format!("malformed descriptor field '{name}'")))?;
            dimension.checked_sub(1).ok_or_else(|| {
              CompileError::Generic(format!("malformed descriptor field '{name}'"))
            })?
          };
          let extent = extents.get(dimension).ok_or_else(|| {
            CompileError::Generic(format!(
              "descriptor field '{name}' has no extent ({} supplied for rank {rank})",
              extents.len()
            ))
          })?;
          Constant::Uint(*extent)
        }
      };
      words.push((field.name, value));
    }
    Ok(Constant::Struct(words))
  }

  /// Store a descriptor built from an extent clause, allocating the payload but
  /// leaving every element uninitialised (`unsafe decl`, LDP-0003 §2.1.11).
  ///
  /// A zero-product shape keeps a null `ptr` and allocates nothing, exactly as
  /// the literal path does (§4.2.4). The capacity word exists only at rank 1 and
  /// a fresh array has no spare room, so it starts equal to the count.
  fn initialize_dynamic_array_from_extents(
    &mut self,
    allocation: ValueId,
    element: &IrType,
    rank: u64,
    extents: &[ValueId],
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let fields = crate::ir::dynamic_array_descriptor_fields(rank).ok_or_else(|| {
      CompileError::Generic(format!(
        "no dynamic-array descriptor layout for rank {rank}"
      ))
    })?;
    let field_offset = |name: &str| -> CompileResult<u64> {
      fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.offset)
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic-array descriptor for rank {rank} has no '{name}' field"
          ))
        })
    };

    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot reserve elements of type '{element}': the element size is not positive"
      )));
    }

    let count = self.emit_product(extents, location);
    let zero = self.builder.const_uint(IrType::U64, 0);
    let is_empty = self.builder.eq(count, zero);

    let payload_slot = self.builder.alloca(IrType::raw_ptr());
    let empty_block = self.builder.create_block("unsafe_array.empty");
    let alloc_block = self.builder.create_block("unsafe_array.alloc");
    let merge_block = self.builder.create_block("unsafe_array.merge");
    self.builder.cond_br(is_empty, empty_block, alloc_block);

    self.builder.position_at(empty_block);
    let null = self.builder.const_null();
    self.builder.store(null, payload_slot);
    self.builder.br(merge_block);

    self.builder.position_at(alloc_block);
    let element_size = self.builder.const_uint(IrType::U64, element_size as u64);
    let bytes = self.builder.checked_mul(
      count,
      element_size,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let payload =
      self.emit_checked_alloc(bytes, "declaring uninitialised array storage", location)?;
    self.builder.store(payload, payload_slot);
    self.builder.br(merge_block);

    self.builder.position_at(merge_block);
    let payload = self.builder.load(payload_slot, IrType::raw_ptr());
    self.builder.store(payload, allocation);
    let rank_word = self.builder.const_uint(IrType::U64, rank);
    let rank_address = self.add_descriptor_offset(allocation, field_offset("rank")?);
    self.builder.store(rank_word, rank_address);
    for (dimension, extent) in extents.iter().enumerate() {
      let field_name = if rank == 1 {
        "count".to_string()
      } else {
        format!("count_{}", dimension + 1)
      };
      let address = self.add_descriptor_offset(allocation, field_offset(&field_name)?);
      self.builder.store(*extent, address);
    }
    if fields.iter().any(|field| field.name == "capacity") {
      let address = self.add_descriptor_offset(allocation, field_offset("capacity")?);
      self.builder.store(count, address);
    }
    Ok(())
  }

  fn try_generate_value_at_assign(&mut self, value_at: &ValueAtAssignStmt) -> CompileResult<()> {
    if value_at.is_unsafe {
      // Raw-pointer store: evaluate the pointer, then the value, then store.
      let ptr_value = self.try_generate_expr(&value_at.pointer)?;
      let value = self.try_generate_expr(&value_at.value)?;
      self.builder.store(value, ptr_value);
      return Ok(());
    }

    let pointer_type_str = self.lookup_expr_type(&value_at.pointer);
    if pointer_type_str.is_empty() || pointer_type_str == "unknown" {
      return Err(CompileError::Generic(
        "safe `value at … = …` operand has no resolvable type".to_string(),
      ));
    }
    let Some((readonly, target_str)) = TypeInference::strip_reference_prefix(&pointer_type_str)
    else {
      return Err(CompileError::Generic(format!(
        "safe `value at … = …` requires a reference, got '{pointer_type_str}'; use `unsafe \
         value at` for a raw pointer (LDP-0012 §3.3.5)"
      )));
    };
    if readonly {
      return Err(CompileError::Generic(
        "cannot write through a `readonly` reference (LDP-0013 §3.1.4)".to_string(),
      ));
    }
    match reference_target_kind(&pointer_type_str) {
      Some(ReferenceTargetKind::Storage) => {}
      Some(ReferenceTargetKind::CountCarrying) => {
        return Err(CompileError::Generic(format!(
          "cannot replace the whole origin '{target_str}' through a count-carrying reference \
           (LDP-0013 §3.1.4)"
        )));
      }
      None => {
        return Err(CompileError::Generic(format!(
          "safe `value at … = …` requires a reference, got '{pointer_type_str}'"
        )));
      }
    }
    if is_lexicon_type_str(target_str) {
      return Err(CompileError::Generic(
        "whole-lexicon replacement through a reference (`value at r = other`) is rejected; \
         mutate the origin's entries instead (LDP-0013 §3.1.4, LDP-0005 §2)"
          .to_string(),
      ));
    }
    let target = self.type_string_to_ir_type(target_str);
    if matches!(target, IrType::Void) {
      return Err(CompileError::Generic(
        "safe `value at … = …` cannot write a nothing value".to_string(),
      ));
    }
    let reference_type = self.type_string_to_ir_type(&pointer_type_str);
    let reference =
      self.try_generate_expr_with_resolved_type(&value_at.pointer, Some(&reference_type))?;
    let reference_value_type = self.get_value_type(reference);
    if !matches!(reference_value_type, IrType::Reference { .. }) {
      return Err(CompileError::Generic(format!(
        "safe `value at … = …` operand produced '{reference_value_type}', expected a reference"
      )));
    }
    let origin = self.reference_address(reference);

    // Optional arrays have their own value-semantics helper (literal built at
    // the inner array type, stored optional copied, old payload destroyed).
    if let IrType::Optional(inner) = &target
      && matches!(inner.as_ref(), IrType::DynamicArray { .. })
    {
      let inner_type = (**inner).clone();
      return self.assign_optional_dynamic_array(origin, &target, &inner_type, &value_at.value);
    }

    // Optional targets infer bare literals from the inner type, while `nothing`
    // needs the optional type itself as context.
    let rhs_hint = match &target {
      IrType::Optional(inner) => {
        if matches!(Self::ungrouped_expr(&value_at.value), Expr::NothingExpr) {
          target.clone()
        } else {
          (**inner).clone()
        }
      }
      other => other.clone(),
    };
    let mut value = self.try_generate_expr_with_resolved_type(&value_at.value, Some(&rhs_hint))?;

    // A variant constructor value is a variant struct until converted to its
    // enum type; normalize before wrapping/storing so the store type is the
    // enum (or optional enum) target type.
    let target_base = match &target {
      IrType::Optional(inner) => inner.as_ref(),
      other => other,
    };
    let value_type = self.get_value_type(value);
    if let (IrType::Struct { name: target_name }, IrType::Struct { name: value_name }) =
      (target_base, &value_type)
      && value_name != target_name
      && self.is_enum_variant_type(value_name, target_name)
    {
      value = self.generate_type_conversion(value, value_type, target_base.clone());
    }

    if self.type_owns_heap_data(&target) {
      let value = self.coerce_optional_assignment(value, &target);
      let value = if self.expr_reads_stored_owning_value(&value_at.value) {
        self.emit_owned_value_copy(value, &target)
      } else if Self::needs_deep_copy(&target)
        && self.expr_borrows_dynamic_array_element(&value_at.value)
      {
        self.builder.deep_copy(value, target.clone())
      } else {
        self.take_statement_temp(value);
        value
      };
      if !self.type_owns_dynamic_array(&target) {
        self.emit_owned_text_destroy(origin, &target);
      }
      self.emit_owned_value_destroy(origin, &target);
      self.builder.store(value, origin);
    } else {
      let value = self.coerce_optional_assignment(value, &target);
      let value = if Self::needs_deep_copy(&target)
        && self.expr_borrows_dynamic_array_element(&value_at.value)
      {
        self.builder.deep_copy(value, target.clone())
      } else {
        value
      };
      self.take_statement_temp(value);
      self.builder.store(value, origin);
    }
    Ok(())
  }

  /// Generate code for an if statement.
  fn generate_if(&mut self, if_stmt: &IfStmt) {
    self.enter_construct();

    // Dead-branch elimination on the leading condition.
    match self.fold_condition(&if_stmt.condition.expr, if_stmt.condition.negated) {
      Some(true) => {
        // Always take the then branch — skip else_if and else entirely.
        let merge_block = self.builder.create_block("if.merge");
        for stmt in &if_stmt.then_branch {
          self.generate_stmt(stmt);
        }
        if !self.builder.is_current_block_terminated() {
          self.builder.br(merge_block);
        }
        self.exit_construct();
        self.builder.position_at(merge_block);
        return;
      }
      Some(false) if if_stmt.else_if_branches.is_empty() => {
        // The then branch is dead. Emit the else branch (if any), else nothing.
        if let Some(else_stmts) = &if_stmt.else_branch {
          let merge_block = self.builder.create_block("if.merge");
          for stmt in else_stmts {
            self.generate_stmt(stmt);
          }
          if !self.builder.is_current_block_terminated() {
            self.builder.br(merge_block);
          }
          self.exit_construct();
          self.builder.position_at(merge_block);
        } else {
          self.exit_construct();
        }
        return;
      }
      _ => {}
    }

    // Evaluate the condition
    let cond_value = self.generate_expr(&if_stmt.condition.expr);
    let cond_value = if if_stmt.condition.negated {
      self.builder.not(cond_value)
    } else {
      cond_value
    };

    // Create basic blocks for all branches
    let then_block = self.builder.create_block("if.then");

    // Determine else block: either explicit else or first else_if
    let (else_block, merge_block) =
      if !if_stmt.else_if_branches.is_empty() || if_stmt.else_branch.is_some() {
        let else_bb = self.builder.create_block("if.else");
        let merge_bb = self.builder.create_block("if.merge");
        (else_bb, merge_bb)
      } else {
        let merge_bb = self.builder.create_block("if.merge");
        (merge_bb, merge_bb)
      };

    // Emit conditional branch
    self.builder.cond_br(cond_value, then_block, else_block);

    // Generate then branch
    self.builder.position_at(then_block);
    for stmt in &if_stmt.then_branch {
      self.generate_stmt(stmt);
    }
    // Branch to merge if no return/exit already terminated the block
    if !self.builder.is_current_block_terminated() {
      self.builder.br(merge_block);
    }

    // Generate else_if branches
    if !if_stmt.else_if_branches.is_empty() {
      let mut current_else_block = else_block;
      for (i, (cond, branch)) in if_stmt.else_if_branches.iter().enumerate() {
        self.builder.position_at(current_else_block);

        // Evaluate this condition
        let branch_cond = self.generate_expr(&cond.expr);
        let branch_cond = if cond.negated {
          self.builder.not(branch_cond)
        } else {
          branch_cond
        };

        // Create block for this branch body
        let branch_body = self.builder.create_block(format!("if.else_if.{i}.body"));

        // Create next else block or merge
        let next_block = if i + 1 < if_stmt.else_if_branches.len() || if_stmt.else_branch.is_some()
        {
          self.builder.create_block(format!("if.else_if.{i}.next"))
        } else {
          merge_block
        };

        // Conditional branch
        self.builder.cond_br(branch_cond, branch_body, next_block);

        // Generate branch body
        self.builder.position_at(branch_body);
        for stmt in branch {
          self.generate_stmt(stmt);
        }
        // Branch to merge if not already terminated
        if !self.builder.is_current_block_terminated() {
          self.builder.br(merge_block);
        }

        current_else_block = next_block;
      }

      // Generate else clause if present, or jump to merge
      if let Some(else_stmts) = &if_stmt.else_branch {
        self.builder.position_at(current_else_block);
        for stmt in else_stmts {
          self.generate_stmt(stmt);
        }
        // Branch to merge if not already terminated
        if !self.builder.is_current_block_terminated() {
          self.builder.br(merge_block);
        }
      } else if current_else_block != merge_block {
        // Only branch to merge if current_else_block is not already the merge block
        // (if it is the merge block, the condition branch already jumps to it directly)
        self.builder.position_at(current_else_block);
        // Branch to merge if not already terminated
        if !self.builder.is_current_block_terminated() {
          self.builder.br(merge_block);
        }
      }
    } else if let Some(else_stmts) = &if_stmt.else_branch {
      // Generate simple else clause
      self.builder.position_at(else_block);
      for stmt in else_stmts {
        self.generate_stmt(stmt);
      }
      // Branch to merge if not already terminated
      if !self.builder.is_current_block_terminated() {
        self.builder.br(merge_block);
      }
    }

    // Continue at merge point only if it's reachable
    // The merge block is reachable if:
    // 1. There's no else_branch (implicit else jumps to merge)
    // 2. OR at least one branch might not terminate
    // For now, conservatively assume merge block is reachable
    // (a full control flow analysis would determine if all paths return)
    self.exit_construct();
    self.builder.position_at(merge_block);
  }

  /// Generate IR for a when statement: one-sided action with no else.
  fn generate_when(&mut self, when_stmt: &WhenStmt) {
    self.enter_construct();

    // Dead-branch elimination: fold the condition to a compile-time boolean.
    match self.fold_condition(&when_stmt.condition.expr, when_stmt.condition.negated) {
      Some(false) => {
        // Body is never executed — emit nothing.
        self.exit_construct();
        return;
      }
      Some(true) => {
        // Body is always executed — emit it inline, then continue at a merge block.
        let merge_block = self.builder.create_block("when.merge");
        for stmt in &when_stmt.body {
          self.generate_stmt(stmt);
        }
        if !self.builder.is_current_block_terminated() {
          self.builder.br(merge_block);
        }
        self.exit_construct();
        self.builder.position_at(merge_block);
        return;
      }
      None => {}
    }

    // Evaluate the condition
    let cond_value = self.generate_expr(&when_stmt.condition.expr);
    let cond_value = if when_stmt.condition.negated {
      self.builder.not(cond_value)
    } else {
      cond_value
    };

    // Create basic blocks
    let body_block = self.builder.create_block("when.body");
    let merge_block = self.builder.create_block("when.merge");

    // Conditional branch: if true → body, else → merge (skip)
    self.builder.cond_br(cond_value, body_block, merge_block);

    // Generate body
    self.builder.position_at(body_block);
    for stmt in &when_stmt.body {
      self.generate_stmt(stmt);
    }
    if !self.builder.is_current_block_terminated() {
      self.builder.br(merge_block);
    }

    // Continue at merge point
    self.exit_construct();
    self.builder.position_at(merge_block);
  }

  /// Generate a runtime warning for a `missing code` statement in debug mode.
  fn generate_missing_code_warning(&mut self, stmt: &MissingCodeStmt) {
    let msg = format!("missing code at line {}", stmt.location.line);
    let warning_expr = Expr::StringLiteral(StringLiteral {
      parts: vec![StringPart::Text(Spanned {
        node: format!("Warning: {}", msg),
        span: stmt.location.clone(),
      })],
      location: stmt.location.clone(),
    });
    self.generate_output(&warning_expr, false, OutputDest::Stderr);
  }

  /// Generate code for `release ptr_expr` — frees heap memory.
  fn generate_release(&mut self, stmt: &ReleaseStmt) -> CompileResult<()> {
    let ptr = self.try_generate_expr(&stmt.pointer)?;
    self
      .builder
      .call_void_named("__lale_free_pointer", vec![ptr]);
    Ok(())
  }

  /// Generate code for `allocate(size_expr)` — allocates heap memory, returns pointer.
  fn generate_allocate(&mut self, allocate: &AllocateExpr) -> ValueId {
    let size = self.generate_expr_with_resolved_type(&allocate.size, Some(&IrType::U64));
    self.builder.call_named_at(
      "__lale_malloc_u64",
      vec![size],
      IrType::raw_ptr(),
      &allocate.location.source_file,
      allocate.location.line as i64,
      allocate.location.col as i64,
    )
  }

  /// Lexicon deep content equality (`==` / `!=`, LDP-0005 §3.8).
  fn try_generate_lexicon_equality(&mut self, bin: &BinaryExpr) -> CompileResult<ValueId> {
    let (left, value_ty) = self.generate_lexicon_receiver(&bin.left, None)?;
    let (right, _right_value_ty) = self.generate_lexicon_receiver(&bin.right, Some(&value_ty))?;
    let equal = self.builder.lexicon_equal(left, right, value_ty);
    Ok(if matches!(bin.operator, BinaryOp::NotEq) {
      self.builder.not(equal)
    } else {
      equal
    })
  }

  /// Generate a lexicon traversal loop (`loop over lex with key and value`,
  /// LDP-0005 §2.3): slots are visited in insertion order and dead slots are
  /// skipped, so the body runs once per live entry.
  fn generate_lexicon_traversal(
    &mut self,
    loop_stmt: &LoopStmt,
    traversal: &crate::ast::definitions::LexiconTraversal,
  ) {
    let (container, value_ty) = Self::unwrap_or_panic(
      self.generate_lexicon_receiver(&traversal.container, None),
      "lexicon traversal receiver",
    );
    let key_ty = IrType::struct_ref("text");

    // The loop variables have no loop-local scope (every Lale loop reuses the
    // enclosing frame), so their slots are frame allocas in the current scope.
    let key_slot = self
      .builder
      .alloca_named(key_ty.clone(), &traversal.key_var.node);
    let value_slot = self
      .builder
      .alloca_named(value_ty.clone(), &traversal.value_var.node);
    self.define_var(
      traversal.key_var.node.clone(),
      key_slot,
      key_ty.clone(),
      None,
    );
    self.define_var(
      traversal.value_var.node.clone(),
      value_slot,
      value_ty.clone(),
      None,
    );

    let header = self.builder.create_block("lexloop.header");
    let body = self.builder.create_block("lexloop.body");
    let alive = self.builder.create_block("lexloop.alive");
    let next = self.builder.create_block("lexloop.next");
    let increment = self.builder.create_block("lexloop.increment");
    let exit = self.builder.create_block("lexloop.exit");

    let zero = self.builder.const_uint(IrType::U64, 0);
    let one = self.builder.const_uint(IrType::U64, 1);
    let slot_alloc = self.builder.alloca_named(IrType::U64, "lexloop.slot");
    self.builder.store(zero, slot_alloc);
    let used = self.builder.lexicon_slot_count(container);

    self.loop_stack.push(exit);
    self.loop_header_stack.push(header);

    self.builder.br(header);
    self.builder.position_at(header);
    let slot = self.builder.load(slot_alloc, IrType::U64);
    let cond = self.builder.lt(slot, used);
    self.builder.cond_br(cond, body, exit);

    self.builder.position_at(body);
    let entry = self
      .builder
      .lexicon_entry_at(container, slot, value_ty.clone());
    let is_alive = self
      .builder
      .extract_field(entry, "lexicon_entry", 0, IrType::Bool);
    self.builder.cond_br(is_alive, alive, next);

    self.builder.position_at(alive);
    let key = self
      .builder
      .extract_field(entry, "lexicon_entry", 1, key_ty.clone());
    let value = self
      .builder
      .extract_field(entry, "lexicon_entry", 2, value_ty.clone());
    // Each `LexiconEntryAt` deep-copies the key and value, so the previous
    // iteration's copies are released before the new ones are stored.
    self.emit_owned_text_destroy(key_slot, &key_ty);
    if self.type_owns_heap_data(&value_ty) {
      if !self.type_owns_dynamic_array(&value_ty) {
        self.emit_owned_text_destroy(value_slot, &value_ty);
      }
      self.emit_owned_value_destroy(value_slot, &value_ty);
    }
    self.builder.store(key, key_slot);
    self.builder.store(value, value_slot);

    self.enter_construct();
    for stmt in &loop_stmt.body {
      self.generate_stmt(stmt);
    }
    self.exit_construct();
    self.builder.br(increment);

    self.builder.position_at(next);
    self.builder.br(increment);

    self.builder.position_at(increment);
    let current = self.builder.load(slot_alloc, IrType::U64);
    let next_slot = self.builder.add(current, one, IrType::U64);
    self.builder.store(next_slot, slot_alloc);
    self.builder.br(header);

    self.loop_stack.pop();
    self.loop_header_stack.pop();
    self.builder.position_at(exit);
  }

  /// Generate code for a loop statement.
  fn generate_loop(&mut self, loop_stmt: &LoopStmt) {
    if let Some(traversal) = &loop_stmt.traversal {
      self.generate_lexicon_traversal(loop_stmt, traversal);
      return;
    }
    // Dead-branch elimination: if an entry condition is provably false, the
    // loop body never executes — skip the entire loop (no loop stacks are
    // needed because the body, and its break/continue/rewind, are not emitted).
    if loop_stmt.range.is_none()
      && let Some(pre_cond) = &loop_stmt.pre_condition
      && self.fold_condition(&pre_cond.expr, pre_cond.negated) == Some(false)
    {
      return;
    }

    let loop_header = self.builder.create_block("loop.header");
    let loop_body = self.builder.create_block("loop.body");
    let loop_exit = self.builder.create_block("loop.exit");

    // Push the exit block onto the loop stack (for break/continue handling)
    // and header block onto loop header stack (for rewind handling)
    self.loop_stack.push(loop_exit);
    self.loop_header_stack.push(loop_header);

    // Handle range-based loops
    if let Some(range) = &loop_stmt.range {
      // Create this block only for range based loops
      let loop_increment = self.builder.create_block("loop.increment");

      // Determine the loop variable IR type
      let var_type = self.type_name_to_ir_type(&range.var_type);

      // Generate end value (start value is generated by try_generate_var_def
      // on the synthetic VarDefStmt injected by the AST builder)
      let end_val = self.generate_expr_with_resolved_type(&range.to, Some(&var_type));

      // Look up the loop variable: the synthetic VarDefStmt has already
      // allocated and initialized it, so we reuse its allocation.
      let var_info = match self.lookup_var(&range.variable.node) {
        Some(info) => info,
        None => panic!(
          "Loop variable '{}' should be registered by synthetic VarDefStmt",
          range.variable.node
        ),
      };
      let loop_var_alloc = self.var_ptr(&var_info);

      // Branch to loop header
      self.builder.br(loop_header);

      // ============ Generate loop header============
      self.builder.position_at(loop_header);

      // Load current loop variable value
      let loop_var_val = self.builder.load(loop_var_alloc, var_type.clone());

      // Check condition BEFORE body: loop_var <= end_val (inclusive upper bound)
      // This ensures the body never executes with values beyond the range.
      let cond = self.builder.le(loop_var_val, end_val);
      self.builder.cond_br(cond, loop_body, loop_exit);

      // ============ Generate loop body ============
      self.builder.position_at(loop_body);
      self.enter_construct();
      for stmt in &loop_stmt.body {
        self.generate_stmt(stmt);
      }
      self.exit_construct();

      // Branch to increment (unconditional — condition already checked in header)
      self.builder.br(loop_increment);

      // ============ Generate loop increment ============
      self.builder.position_at(loop_increment);
      // Increment loop variable by the step amount (defaults to 1)
      let step_val = if let Some(step_expr) = &range.step {
        self.generate_expr_with_resolved_type(step_expr, Some(&var_type))
      } else {
        // Default step = 1, using the correct constant type
        match &var_type {
          IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 => {
            self.builder.const_uint(var_type.clone(), 1)
          }
          IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64 => {
            self.builder.const_int(var_type.clone(), 1)
          }
          IrType::F16 | IrType::F32 | IrType::F64 => {
            self.builder.const_float(var_type.clone(), 1.0)
          }
          other => {
            ice!(
              "Unsupported loop variable type {:?} — semantic analysis should have rejected this",
              other
            );
          }
        }
      };
      let next_val = self.builder.add(loop_var_val, step_val, var_type.clone());
      self.builder.store(next_val, loop_var_alloc);

      // Branch back to header
      self.builder.br(loop_header);
    } else {
      // Infinite loop (or loop with conditions)
      self.builder.br(loop_header);

      self.builder.position_at(loop_header);

      // Handle entry condition if present
      if let Some(pre_cond) = &loop_stmt.pre_condition {
        let cond_val = self.generate_expr(&pre_cond.expr);
        let cond_val = if pre_cond.negated {
          self.builder.not(cond_val)
        } else {
          cond_val
        };

        self.builder.cond_br(cond_val, loop_body, loop_exit);
      } else {
        // No entry condition: always enter body
        self.builder.br(loop_body);
      }

      // ============ Generate loop body============
      self.builder.position_at(loop_body);
      self.enter_construct();
      for stmt in &loop_stmt.body {
        self.generate_stmt(stmt);
      }
      self.exit_construct();

      // Handle post-condition if present
      if let Some(post_cond) = &loop_stmt.post_condition {
        let cond_val = self.generate_expr(&post_cond.expr);
        let cond_val = if post_cond.negated {
          self.builder.not(cond_val)
        } else {
          cond_val
        };

        self.builder.cond_br(cond_val, loop_exit, loop_body);
      } else {
        // No post-condition: loop back to body (entry condition is a one‑time gate)
        self.builder.br(loop_body);
      }
    }

    // Pop loop exit and header blocks from stacks
    self.loop_stack.pop();
    self.loop_header_stack.pop();

    // Continue at loop exit
    self.builder.position_at(loop_exit);
  }

  /// Generate code for a return statement.
  fn generate_return(&mut self, ret: &ReturnStmt) {
    let return_type = self.current_return_type.clone();

    // Compute the value to return (wrapped in optional if needed), or None for void.
    let value_to_store: Option<ValueId> = if let Some(value_expr) = &ret.value {
      // `return nothing` in a void function is a no-op return.
      if matches!(value_expr, Expr::NothingExpr) && matches!(&return_type, Some(IrType::Void)) {
        None
      } else {
        let moves_local = self.return_moves_local(value_expr);
        // For Optional(T) return types, resolve to the inner type T so that
        // `return 42` in `fn f() returns i64?` generates 42 as i64.
        let resolved_ret_type = return_type.clone().map(|rt| match rt {
          IrType::Optional(inner) => *inner,
          other => other,
        });
        let value = self.generate_expr_with_resolved_type(value_expr, resolved_ret_type.as_ref());
        let generated_value = value;
        // Ownership transfer (LDP-0003 §3.1.2): a returned *local* hands its
        // heap buffers to the caller, so the frame cleanup must not release
        // them. The local is cleared at this return site — not marked
        // compile-time — so a sibling path that keeps the value still releases
        // it. A parameter is caller-owned and a global is never moved-from, so
        // neither transfers. A local dynamic array's payload is moved by the
        // descriptor clear in the array branch below.
        if moves_local
          && let Expr::Identifier(ident) = value_expr
          && ident.path.len() == 1
          && let Some(var_info) = self.lookup_var(&ident.path[0])
          && !matches!(var_info.var_type, IrType::Lexicon { .. })
        {
          self.emit_ownership_clear(var_info.allocation, &var_info.var_type);
        }
        // A returned value that only borrows buffers owned elsewhere — an array
        // element, a struct field, or a global — gets an independent copy,
        // because its owner keeps them. Only `return a` of a named local moves
        // (LDP-0003 §3.1.2).
        let value = match &resolved_ret_type {
          Some(ret_ty)
            if Self::needs_deep_copy(ret_ty)
              && !matches!(ret_ty, IrType::DynamicArray { .. })
              && !moves_local
              && Self::expr_is_owned_place(value_expr) =>
          {
            if self.type_owns_heap_data(ret_ty) {
              self.emit_owned_value_copy(value, ret_ty)
            } else {
              self.builder.deep_copy(value, ret_ty.clone())
            }
          }
          _ => value,
        };
        // Returning an rvalue moves it to the caller (LDP-0003 §3.1.2), so the
        // statement-temporary release must not free it here as well.
        if !Self::expr_is_owned_place(value_expr) {
          self.take_statement_temp(generated_value);
        }
        // A dynamic array is returned by value: the four descriptor words travel,
        // not an address into this frame. A local's payload transfers to the
        // caller; a global's payload stays put, so the return materialises a heap
        // copy (LDP-0003 §3.1.2).
        let wrapped = if matches!(&return_type, Some(IrType::DynamicArray { .. })) {
          let array_type = match &return_type {
            Some(array_type) => array_type.clone(),
            None => ice!("dynamic-array return type missing"),
          };
          let value = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
            self.builder.load(value, array_type.clone())
          } else {
            value
          };
          match self.dynamic_array_return_source(value_expr) {
            DynamicArrayReturnSource::Local(slot) => {
              // Move out: the caller owns the payload now, so the slot is left in
              // the zero-product shape (null `ptr`, zero extents). Every later
              // destructor — the frame cleanup's element loop and `Destroy` — is
              // then a no-op on this path. Cleared at the return site, not
              // compile-time, so a sibling branch returning a different local
              // still releases its own payload.
              match &array_type {
                IrType::DynamicArray { rank, .. } => {
                  self.emit_dynamic_array_clear_descriptor(slot, *rank)
                }
                other => ice!("dynamic-array return type expected, got '{other}'"),
              }
              value
            }
            DynamicArrayReturnSource::Global => {
              self.emit_dynamic_array_deep_copy(value, &array_type)
            }
            DynamicArrayReturnSource::Borrowed => {
              self.emit_dynamic_array_deep_copy(value, &array_type)
            }
            DynamicArrayReturnSource::OwnedRvalue => value,
          }
        } else if let Some(IrType::Lexicon {
          key,
          value: value_ty,
        }) = &return_type
        {
          // A lexicon is returned by value: the 56-byte descriptor travels,
          // not an address into this frame. A stored expression evaluates to
          // its slot pointer, so load the descriptor; a moved local is then
          // cleared so frame cleanup releases nothing. A borrowed place was
          // copied by the owned-value copy above, and an rvalue already owns
          // its buffers.
          let value_ty = (**value_ty).clone();
          let lex_type = IrType::lexicon((**key).clone(), value_ty.clone());
          let descriptor = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
            self.builder.load(value, lex_type.clone())
          } else {
            value
          };
          if moves_local
            && let Expr::Identifier(ident) = value_expr
            && ident.path.len() == 1
            && let Some(var_info) = self.lookup_var(&ident.path[0])
          {
            let empty = self.builder.lexicon_init(value_ty);
            self.builder.store(empty, var_info.allocation);
          }
          descriptor
        } else if let Some(IrType::Optional(inner)) = &return_type
          && matches!(inner.as_ref(), IrType::DynamicArray { .. })
        {
          // An optional array travels by value like a bare array descriptor, and
          // then sits in the optional payload. The generated value is the
          // descriptor's *address* for a local or global, so it must be loaded
          // (and a local moved out) before wrapping.
          let array_type = (**inner).clone();
          if matches!(self.get_value_type(value), IrType::Optional(_)) {
            value
          } else {
            let descriptor = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
              self.builder.load(value, array_type.clone())
            } else {
              value
            };
            let descriptor = match self.dynamic_array_return_source(value_expr) {
              DynamicArrayReturnSource::Local(slot) => {
                match &array_type {
                  IrType::DynamicArray { rank, .. } => {
                    self.emit_dynamic_array_clear_descriptor(slot, *rank)
                  }
                  other => ice!("dynamic-array return type expected, got '{other}'"),
                }
                descriptor
              }
              // A global and a borrowed value keep their payload, so the return
              // materialises a heap copy (LDP-0003 §3.1.2).
              DynamicArrayReturnSource::Global | DynamicArrayReturnSource::Borrowed => {
                self.emit_dynamic_array_deep_copy(descriptor, &array_type)
              }
              // An rvalue — an array literal or `.dimensions` — is this frame's
              // own payload and transfers to the caller as-is (mirroring the
              // bare-array branch above). Copying here would leave the original
              // allocation unreleased. The statement-temporary release already
              // skipped it: a literal is not an owned place, so its descriptor
              // was claimed at the return site.
              DynamicArrayReturnSource::OwnedRvalue => descriptor,
            };
            self.build_optional_wrap(descriptor, &array_type)
          }
        } else if let Some(IrType::Optional(inner)) = &return_type {
          // If the function returns T?, wrap the value as optional if not already.
          let value_type = self.get_value_type(value);
          if !matches!(value_type, IrType::Optional(_))
            && !Self::is_optional_struct_type(&value_type)
          {
            self.build_optional_wrap(value, inner)
          } else {
            value
          }
        } else {
          value
        };
        Some(wrapped)
      }
    } else {
      // Bare return: produce `nothing` optional if T?, else void.
      if let Some(IrType::Optional(inner)) = &return_type {
        Some(self.build_optional_none(inner))
      } else {
        None
      }
    };

    // Any owned temporary still live at a return is dead on this path: the
    // function is leaving, so release it before the epilogue branch. A
    // temporary from an enclosing statement is unreachable from here and is
    // released by the path that continues instead (LDP-0003 §3.1.2).
    self.release_statement_temporaries(0);

    // Store the return value into the return slot (non-void functions).
    if let (Some(slot), Some(val)) = (self.current_return_slot, value_to_store) {
      self.builder.store(val, slot);
    }

    // Branch to the shared epilogue, which runs on-exit statements and
    // frame reclamation before returning.
    let epilogue = self
      .current_epilogue
      .unwrap_or_else(|| ice!("return statement outside a function with an epilogue"));
    self.builder.br(epilogue);
  }

  /// Generate code for an exit program statement.
  fn generate_exit_program(&mut self, exit: &ExitProgramStmt) {
    let code = exit.code.unwrap_or(0);
    let code_val = self.builder.const_int(IrType::I32, code as i64);
    self.builder.call_void_named("__lale_exit", vec![code_val]);
  }

  /// Generate code for a stdout write statement.
  /// Generate assert: if condition is false, call __lale_error and exit.
  /// In release mode (is_debug = false), emits nothing.
  fn generate_assert(&mut self, assert: &AssertStmt) {
    if !self.is_debug {
      return;
    }
    // For an equality assert (`assert a == b`), capture the operand values so
    // the failure message can report "expected b, found a". Other conditions
    // keep the location-only message.
    let (cond, expected, found) = match &assert.condition {
      Expr::Binary(bin)
        if bin.operator == BinaryOp::Eq && self.optional_nothing_operand(bin).is_none() =>
      {
        let lhs = self.generate_expr(&bin.left);
        let lhs_type = self.get_value_type(lhs);
        let rhs = self.generate_expr_with_resolved_type(&bin.right, Some(&lhs_type));
        let cond = self.builder.eq(lhs, rhs);
        (cond, Some(rhs), Some(lhs))
      }
      _ => {
        let cond = self.generate_expr(&assert.condition);
        (cond, None, None)
      }
    };
    let false_val = self.builder.const_bool(false);
    let is_false = self.builder.eq(cond, false_val);
    let fail_block = self.builder.create_block("assert.fail");
    let cont_block = self.builder.create_block("assert.cont");
    self.builder.cond_br(is_false, fail_block, cont_block);
    self.builder.position_at(fail_block);

    if self.in_test_case {
      // In test mode, `assert` reports the failure for the current test case
      // and continues so remaining cases still execute. The interpreter prints
      // `Fail: suite / case` when it reaches TestFail, and the shared TestEnd
      // suppresses the normal `Pass:` report.
      self.builder.test_fail(
        &assert.location.source_file,
        assert.location.line as i64,
        assert.location.col as i64,
        expected,
        found,
      );
      self.builder.br(cont_block);
    } else {
      let cond_str = ExpressionAnalyzer::expr_to_string(&assert.condition);
      let msg = format!(
        "Assertion failed: assert {} at {}:{}",
        cond_str, assert.location.source_file, assert.location.line
      );
      let msg_len_val = self.builder.const_int(IrType::I64, msg.len() as i64);
      // `write` takes the message's data pointer and byte length, not the `text`
      // descriptor struct (T-053).
      let msg_ptr = self.builder.const_string_ptr(msg);
      let fd = self.builder.const_int(IrType::I32, 2);
      self
        .builder
        .call_named("write", vec![fd, msg_ptr, msg_len_val], IrType::I64);
      let code = self.builder.const_int(IrType::I32, 1);
      self.builder.call_void_named("__lale_exit", vec![code]);
    }
    self.builder.position_at(cont_block);
  }

  /// Generate a switch statement: enum dispatch or open value dispatch.
  fn generate_switch(&mut self, switch: &SwitchStmt) {
    let scrutinee_type = self.lookup_expr_type(&switch.value);
    if scrutinee_type == "unknown" {
      return;
    }

    self.enter_construct();
    if self.enum_variants.contains_key(&scrutinee_type) {
      self.generate_enum_switch(switch, &scrutinee_type);
    } else {
      self.generate_value_switch(switch, &scrutinee_type);
    }
    self.exit_construct();
  }

  /// Generate a switch over an enum: read discriminant, build IfElse chain.
  ///
  /// A payload binding is a **write-through borrow** of the enum's payload
  /// (T-044): it is the address of the active variant's field in the enum's
  /// storage, so mutating the binding — including a buffer reallocation by
  /// `grow`, `shrink`, or lexicon insertion — updates the enum itself.
  fn generate_enum_switch(&mut self, switch: &SwitchStmt, enum_type: &str) {
    let variants = match self.enum_variants.get(enum_type) {
      Some(v) => v.clone(),
      None => return,
    };

    // Build a map from variant name to discriminant index
    let disc_map: std::collections::HashMap<&str, usize> = variants
      .iter()
      .map(|(name, idx)| (name.as_str(), *idx))
      .collect();

    // The scrutinee storage. An addressable place (a variable, field, or
    // element) is used in place, so a payload binding aliases the enum's own
    // storage. Any other scrutinee is an rvalue: evaluate it once, move it into
    // an owning spill slot, and release that slot with the statement.
    let enum_storage = if let Some(storage) = self.switch_scrutinee_place(&switch.value) {
      storage
    } else {
      let enum_val = self.generate_expr(&switch.value);
      // The value moves into the slot; the statement-temporary release must
      // not also destroy the moved-from register image.
      self.take_statement_temp(enum_val);
      let slot = self.builder.alloca(IrType::struct_ref(enum_type));
      self.builder.store(enum_val, slot);
      self.register_owned_temp_as(slot, IrType::struct_ref(enum_type));
      slot
    };

    // Read the discriminant at field 0 of the (word-aligned) enum storage;
    // every variant puts it at offset 0, so any variant names the same slot.
    let first_variant_name = format!("{}__{}", enum_type, variants[0].0);
    let disc_ptr = self
      .builder
      .get_field_ptr(enum_storage, &first_variant_name, 0u32);
    let disc_val = self.builder.load(disc_ptr, IrType::I64);

    // Names bound in every arm with the same type stay readable after the
    // switch. Each arm stores its field address into one shared pointer slot,
    // and the merge block re-binds the name to the address the executed arm
    // stored.
    let binding_slots = self.switch_shared_binding_slots(switch, enum_type);

    // After the switch, execution continues here
    let cont_block = self.builder.create_block("switch.cont");

    // Build if-else chain for each case
    let num_cases = switch.cases.len();
    for (case_idx, case) in switch.cases.iter().enumerate() {
      let SwitchPattern::Enum {
        variant_name,
        fields,
        ..
      } = &case.pattern
      else {
        // Rejected in semantic analysis; skip code generation for this arm.
        continue;
      };

      let disc_idx = *disc_map.get(variant_name.node.as_str()).unwrap_or_else(|| {
        ice!(
          "generate_enum_switch: variant '{}' not found in discriminator map for enum",
          variant_name.node
        );
      });
      let is_last_case = case_idx == num_cases - 1 && switch.default_case.is_none();

      if !is_last_case {
        let disc_const = self.builder.const_int(IrType::I64, disc_idx as i64);
        let cmp = self.builder.eq(disc_val, disc_const);
        let then_block = self
          .builder
          .create_block(format!("switch.arm_{}", case_idx));
        let else_block = self
          .builder
          .create_block(format!("switch.arm_{}_next", case_idx));
        self.builder.cond_br(cmp, then_block, else_block);

        // Then block: generate case body
        self.builder.position_at(then_block);
        self.generate_enum_switch_case_body(
          case,
          fields,
          enum_storage,
          enum_type,
          &variant_name.node,
          &binding_slots,
        );
        self.builder.br(cont_block);

        // Else block: continue to next comparison
        self.builder.position_at(else_block);
      } else {
        // Last case with no default: no comparison needed, just emit body
        self.generate_enum_switch_case_body(
          case,
          fields,
          enum_storage,
          enum_type,
          &variant_name.node,
          &binding_slots,
        );
        self.builder.br(cont_block);
      }
    }

    // Default case: if present, emit at the end of the chain
    if let Some(default_body) = &switch.default_case {
      for stmt in default_body {
        Self::unwrap_or_panic(self.try_generate_stmt(stmt), "switch default body");
      }
      self.builder.br(cont_block);
    }

    // Continue after the switch
    self.builder.position_at(cont_block);
    for (name, (slot, field_type)) in binding_slots {
      let ptr = self.builder.load(slot, IrType::raw_ptr());
      self.define_var(name, ptr, field_type, None);
      self.borrowed_bindings.insert(ptr);
    }
  }

  /// The shared pointer slot of each binding name bound by every case with one
  /// consistent type. Preserves first-appearance order for deterministic IR.
  fn switch_shared_binding_slots(
    &mut self,
    switch: &SwitchStmt,
    enum_type: &str,
  ) -> Vec<(String, (ValueId, IrType))> {
    struct SlotInfo {
      name: String,
      count: usize,
      field_type: Option<IrType>,
      consistent: bool,
    }
    let mut infos: Vec<SlotInfo> = Vec::new();
    for case in &switch.cases {
      let SwitchPattern::Enum {
        variant_name,
        fields,
        ..
      } = &case.pattern
      else {
        continue;
      };
      let variant_type_name = format!("{}__{}", enum_type, variant_name.node);
      for (idx, field) in fields.iter().enumerate() {
        if let SwitchPatternField::Bind(name) = field {
          let field_type = self.get_variant_field_type(&variant_type_name, (idx + 1) as u32);
          match infos.iter_mut().find(|info| info.name == *name) {
            Some(info) => {
              info.count += 1;
              if info.field_type.as_ref() != Some(&field_type) {
                info.consistent = false;
              }
            }
            None => infos.push(SlotInfo {
              name: name.clone(),
              count: 1,
              field_type: Some(field_type),
              consistent: true,
            }),
          }
        }
      }
    }
    let num_cases = switch.cases.len();
    let mut slots = Vec::new();
    for info in infos {
      if info.count == num_cases
        && info.consistent
        && let Some(field_type) = info.field_type
      {
        let slot = self.builder.alloca(IrType::raw_ptr());
        slots.push((info.name, (slot, field_type)));
      }
    }
    slots
  }

  /// The storage address of an enum switch scrutinee when it denotes an
  /// addressable place; `None` for an rvalue.
  fn switch_scrutinee_place(&mut self, expr: &Expr) -> Option<ValueId> {
    if !self.switch_scrutinee_is_place(expr) {
      return None;
    }
    Some(self.generate_pointer_to(expr))
  }

  fn switch_scrutinee_is_place(&mut self, expr: &Expr) -> bool {
    match Self::ungrouped_expr(expr) {
      Expr::Identifier(id) => {
        let var_name = self.identifier_var_name(id);
        self.lookup_var(&var_name).is_some() || self.lookup_imported_global(&var_name).is_some()
      }
      Expr::MemberAccess(member) => self.switch_scrutinee_is_place(&member.object),
      Expr::ArrayIndex(index) => self.switch_scrutinee_is_place(&index.array),
      _ => false,
    }
  }

  /// Resolve the name an identifier uses in the IR generator's scope map.
  fn identifier_var_name(&self, id: &IdentifierExpr) -> String {
    if id.path.len() > 1 && self.enum_types.contains(&id.path[0]) {
      id.path.last().cloned().unwrap_or_default()
    } else {
      id.path.join(".")
    }
  }

  /// Generate a switch over an open value type: compare the scrutinee against each literal.
  fn generate_value_switch(&mut self, switch: &SwitchStmt, scrutinee_type: &str) {
    let scrutinee_ir_type = self.type_string_to_ir_type(scrutinee_type);
    let scrutinee_val = self.generate_expr(&switch.value);

    let cont_block = self.builder.create_block("switch.cont");

    let num_cases = switch.cases.len();
    for (case_idx, case) in switch.cases.iter().enumerate() {
      let SwitchPattern::Literal { value, .. } = &case.pattern else {
        // Rejected in semantic analysis; skip code generation for this arm.
        continue;
      };

      let is_last_case = case_idx == num_cases - 1 && switch.default_case.is_none();

      if !is_last_case {
        let case_val = self.generate_expr_with_resolved_type(value, Some(&scrutinee_ir_type));
        let cmp = self.builder.eq(scrutinee_val, case_val);
        let then_block = self
          .builder
          .create_block(format!("switch.arm_{}", case_idx));
        let else_block = self
          .builder
          .create_block(format!("switch.arm_{}_next", case_idx));
        self.builder.cond_br(cmp, then_block, else_block);

        self.builder.position_at(then_block);
        for stmt in &case.body {
          Self::unwrap_or_panic(self.try_generate_stmt(stmt), "switch case body");
        }
        self.builder.br(cont_block);

        self.builder.position_at(else_block);
      } else {
        // This arm only runs without a `default`, which semantic analysis
        // rejects for open value types. Emit the body defensively.
        for stmt in &case.body {
          Self::unwrap_or_panic(self.try_generate_stmt(stmt), "switch case body");
        }
        self.builder.br(cont_block);
      }
    }

    if let Some(default_body) = &switch.default_case {
      for stmt in default_body {
        Self::unwrap_or_panic(self.try_generate_stmt(stmt), "switch default body");
      }
      self.builder.br(cont_block);
    }

    self.builder.position_at(cont_block);
  }

  /// Generate the body of a single enum switch case: bind the variant's fields and
  /// execute statements.
  ///
  /// Each binding is the **address of the active variant's field** in the
  /// enum's storage, not a copied descriptor (T-044). Reading and mutating it
  /// therefore writes through to the enum; a consumer that would outlive the
  /// enum (a return, a variable binding) copies at that site, exactly as it does
  /// for an array element or a struct field (LDP-0003 §3.1.2).
  fn generate_enum_switch_case_body(
    &mut self,
    case: &SwitchCase,
    fields: &[SwitchPatternField],
    enum_storage: ValueId,
    enum_type: &str,
    variant_name: &str,
    binding_slots: &[(String, (ValueId, IrType))],
  ) {
    let variant_type_name = format!("{}__{}", enum_type, variant_name);

    for (idx, field) in fields.iter().enumerate() {
      match field {
        SwitchPatternField::Bind(name) => {
          // Field index: +1 to skip the discriminant at field 0
          let field_idx = (idx + 1) as u32;
          let field_type = self.get_variant_field_type(&variant_type_name, field_idx);
          let field_ptr = self.builder.get_field_ptr_typed(
            enum_storage,
            &variant_type_name,
            field_idx,
            field_type.clone(),
          );
          if let Some((_, (slot, _))) = binding_slots.iter().find(|(bound, _)| bound == name) {
            let raw = self.builder.bitcast(field_ptr, IrType::raw_ptr());
            self.builder.store(raw, *slot);
          }
          self.define_var(name.clone(), field_ptr, field_type, None);
          // The binding aliases the enum's payload, so the frame cleanup must
          // not release what the enum still owns.
          self.borrowed_bindings.insert(field_ptr);
        }
        SwitchPatternField::Discard => {
          // _ field — skip, no binding
        }
      }
    }

    // Generate case body statements
    for stmt in &case.body {
      Self::unwrap_or_panic(self.try_generate_stmt(stmt), "switch case body");
    }
  }

  /// Generate a match statement: evaluate guard conditions in order, run first matching arm.
  fn generate_match(&mut self, match_stmt: &MatchStmt) {
    self.enter_construct();

    // Dead-branch elimination on the leading guard: if it is provably true, emit
    // that arm's body and skip the remaining arms and the else arm.
    if let Some(first_arm) = match_stmt.arms.first()
      && self.fold_condition(&first_arm.guard.expr, first_arm.guard.negated) == Some(true)
    {
      let merge_block = self.builder.create_block("match.merge");
      for stmt in &first_arm.body {
        self.generate_stmt(stmt);
      }
      if !self.builder.is_current_block_terminated() {
        self.builder.br(merge_block);
      }
      self.exit_construct();
      self.builder.position_at(merge_block);
      return;
    }

    // Create merge block
    let merge_block = self.builder.create_block("match.merge");

    // For each arm, create a condition check block and body block
    // Chain them: if arm0 matches → body0, else → check arm1, etc.
    // If no arm matches → else_arm or merge
    let mut next_check_block: Option<BlockId> = None; // first arm starts inline

    for (i, arm) in match_stmt.arms.iter().enumerate() {
      let body_block = self.builder.create_block(format!("match.arm{}.body", i));
      let check_block = if i + 1 < match_stmt.arms.len() || !match_stmt.else_arm.is_empty() {
        self.builder.create_block(format!("match.arm{}.check", i))
      } else {
        merge_block
      };

      // Position at the check/start point
      if let Some(prev_check) = next_check_block {
        self.builder.position_at(prev_check);
      }

      // Evaluate guard condition
      let cond = self.generate_expr(&arm.guard.expr);
      let cond = if arm.guard.negated {
        self.builder.not(cond)
      } else {
        cond
      };
      self.builder.cond_br(cond, body_block, check_block);

      // Generate body
      self.builder.position_at(body_block);
      for stmt in &arm.body {
        self.generate_stmt(stmt);
      }
      if !self.builder.is_current_block_terminated() {
        self.builder.br(merge_block);
      }

      next_check_block = Some(check_block);
    }

    // Generate else arm or jump to merge
    if !match_stmt.else_arm.is_empty() {
      if let Some(last_check) = next_check_block {
        self.builder.position_at(last_check);
      }
      for stmt in &match_stmt.else_arm {
        self.generate_stmt(stmt);
      }
      if !self.builder.is_current_block_terminated() {
        self.builder.br(merge_block);
      }
    } else if let Some(last_check) = next_check_block {
      // If last_check is already merge_block, the cond_br from the last arm
      // already handles reaching it — don't emit a self-looping branch.
      if last_check != merge_block {
        self.builder.position_at(last_check);
        if !self.builder.is_current_block_terminated() {
          self.builder.br(merge_block);
        }
      }
    }

    self.exit_construct();
    self.builder.position_at(merge_block);
  }

  /// Get the IR type of a specific field in a variant struct.
  /// field_idx is the 0-based index into the struct (0 = discriminant, 1+ = variant fields).
  fn get_variant_field_type(&self, variant_type_name: &str, field_idx: u32) -> IrType {
    if field_idx == 0 {
      return IrType::I64; // discriminant is always i64
    }
    // field_types stores only variant fields (without discriminant), so subtract 1
    let layout_idx = (field_idx - 1) as usize;
    if let Some(layout) = self.type_layouts.get(variant_type_name)
      && let Some(ft) = layout.field_types.get(layout_idx)
    {
      return ft.clone();
    }
    IrType::I64 // fallback
  }

  fn generate_stdout(&mut self, write: &StdoutStmt) {
    self.generate_output(&write.value, write.inline, OutputDest::Stdout);
  }

  /// Generate code for a stderr warn statement.
  fn generate_stderr(&mut self, warn: &StderrStmt) {
    let yellow = self.a_yellow();
    self.generate_leveled_output("Warn", 2, yellow, &warn.value, &warn.location, false);
  }

  /// Generate code for a log statement: `log expr` → stderr with a `Log` level token.
  fn generate_log(&mut self, log: &LogStmt) {
    self.generate_leveled_output("Log", 3, "", &log.value, &log.location, false);
  }

  /// Build an expression that calls the runtime `__lale_timestamp()` hook.
  fn timestamp_expr(&self, location: SourceLocation) -> Expr {
    Expr::FnCallExpr(FnCall {
      target: Spanned::new(vec!["__lale_timestamp".to_string()], location.clone()),
      arguments: vec![],
      unit: None,
      location,
      comments: AttachedComments::default(),
      inline_comments: vec![],
    })
  }

  /// Build an expression that calls the `__lale_read_uptime()` hook.
  ///
  /// Unlike `__lale_timestamp` (a pure extern resolved via a special case in
  /// `generate_fn_call_expr`), `__lale_read_uptime` is a stdlib `export fn` in
  /// `core.lale`, so this call resolves through the ordinary symbol-manager path
  /// and returns `u64 in <ns>` (an `IrType::U64` value).
  fn uptime_expr(&self, location: SourceLocation) -> Expr {
    Expr::FnCallExpr(FnCall {
      target: Spanned::new(vec!["__lale_read_uptime".to_string()], location.clone()),
      arguments: vec![],
      unit: None,
      location,
      comments: AttachedComments::default(),
      inline_comments: vec![],
    })
  }

  /// Generate a leveled diagnostic line:
  /// `<Level>\t<UTC>\t<uptime s>\t<delta µs>\t[<file>\t<line>\t<fn>\t]<message>`.
  ///
  /// Columns (tab-separated, message last):
  ///   1. `Log`/`Warn`/`Alert` token (colored for warn/alert, color wraps the line).
  ///   2. UTC wall-clock timestamp (`__lale_timestamp`), or empty when unavailable.
  ///   3. Absolute uptime in seconds with fixed six-decimal formatting
  ///      (`__lale_read_uptime` ÷ 1e9, `places 6`).
  ///   4. Delta since the previous log in whole microseconds (signed `i64`; 0 for
  ///      the first log, and negative only under a multithreaded race on the cell).
  ///
  /// Debug builds insert `file`/`line`/`function` after the delta column.
  ///
  /// `severity` is the statement's intrinsic verbosity (1=alert, 2=warn, 3=log).
  /// The line is emitted only when `severity <= __lale_log_level()` at runtime.
  /// The guard is a block-level branch, so a suppressed statement does not
  /// evaluate its message or build its string (short-circuit).
  fn generate_leveled_output(
    &mut self,
    level: &str,
    severity: i32,
    color: &str,
    value: &Expr,
    location: &SourceLocation,
    inline: bool,
  ) {
    let threshold = self
      .builder
      .call_named("__lale_log_level", vec![], IrType::I32);
    let severity_val = self.builder.const_int(IrType::I32, i64::from(severity));
    let enabled = self.builder.le(severity_val, threshold);

    let body_block = self.builder.create_block("log.body");
    let merge_block = self.builder.create_block("log.merge");
    self.builder.cond_br(enabled, body_block, merge_block);
    self.builder.position_at(body_block);

    // Read the monotonic boot-time clock once; the delta column is derived from
    // it against the previous emitted log's value (a hidden IR global).
    let uptime_call = self.uptime_expr(location.clone());
    let current_ns = self.generate_expr(&uptime_call);
    let delta_us = self.generate_log_delta(current_ns);

    // Build the line left-to-right as text values.
    let mut parts: Vec<ValueId> = Vec::new();

    // Column 1: level token (+ color, which wraps the whole line).
    parts.push(self.builder.const_string(format!("{}{}\t", color, level)));

    // Column 2: UTC wall-clock timestamp, or empty when the hook is unavailable.
    // (`__lale_timestamp` is a builtin extern today; revisit this check when it
    // moves to the stdlib — see doc/TODO.md.)
    let utc_text = if self.builder.module().has_extern_func("__lale_timestamp") {
      let ts_call = self.timestamp_expr(location.clone());
      self.generate_expr(&ts_call)
    } else {
      self.builder.const_string("")
    };
    parts.push(utc_text);
    parts.push(self.builder.const_string("\t"));

    // Column 3: absolute uptime in seconds, fixed six decimal places (LDP-0014
    // `format places 6`; the logger column is microsecond precision).
    let uptime_f64 = self.builder.ui_to_fp(current_ns, IrType::F64);
    let nanos_per_sec = self.builder.const_float(IrType::F64, 1e9);
    let seconds = self.builder.div(uptime_f64, nanos_per_sec, IrType::F64);
    let saved_spec = self.format_spec;
    self.format_spec = FormatSpecIr {
      flags: FormatFlagsIr::Const(HAS_PLACES_BIT),
      width: None,
      places: Some(self.builder.const_uint(IrType::U32, 6)),
      significant: None,
      limit: None,
      group: None,
    };
    let abs_text = self.call_format_float(seconds, &IrType::F64);
    self.format_spec = saved_spec;
    let abs_text = self.as_text_value(abs_text);
    parts.push(abs_text);
    parts.push(self.builder.const_string("\t"));

    // Column 4: delta in whole microseconds (signed; may be negative).
    let delta_text = self.call_int_to_str(delta_us, &IrType::I64, false);
    parts.push(delta_text);
    parts.push(self.builder.const_string("\t"));

    // Debug builds: source file, line, and function.
    if self.is_debug {
      let fn_name = self
        .current_function
        .clone()
        .unwrap_or_else(|| "<global>".to_string());
      parts.push(self.builder.const_string(format!(
        "{}\t{}\t{}\t",
        location.source_file, location.line, fn_name
      )));
    }

    // Final column: the message.
    parts.push(self.message_to_text(value, location));

    // Close the color span (whole line is colored for warn/alert).
    if !color.is_empty() {
      parts.push(self.builder.const_string(self.a_reset()));
    }

    // Concatenate left-to-right and emit to stderr.
    let mut line = parts[0];
    for part in parts.iter().skip(1) {
      line = self.builder.concat(line, *part);
    }
    self.generate_output_text(line, inline, self.diagnostic_dest());

    if !self.builder.is_current_block_terminated() {
      self.builder.br(merge_block);
    }
    self.builder.position_at(merge_block);
  }

  /// Compute the delta column: the time since the previously emitted log,
  /// rounded to the nearest microsecond (ties away from zero), as a signed `i64`.
  ///
  /// The cell (`LOG_LAST_UPTIME_GLOBAL`) stores the raw nanosecond uptime of the
  /// last emitted log, initialized to the `u64::MAX` sentinel meaning "none yet".
  /// A signed subtraction keeps a negative result representable instead of
  /// trapping on unsigned underflow — a negative delta is a deliberate signal of
  /// a multithreaded race on the unsynchronized cell.
  fn generate_log_delta(&mut self, current_ns: ValueId) -> ValueId {
    self.ensure_log_delta_global();

    let global_ptr = self.builder.global_addr_by_name(LOG_LAST_UPTIME_GLOBAL);
    let last_ns = self.builder.load(global_ptr, IrType::U64);
    // Update the cell for the next delta.
    self.builder.store(current_ns, global_ptr);

    let current_i64 = self.builder.bitcast(current_ns, IrType::I64);
    let last_i64 = self.builder.bitcast(last_ns, IrType::I64);

    // `u64::MAX` bitcasts to `-1`, so a negative `last_i64` means "first log".
    let sentinel = self.builder.const_int(IrType::I64, -1);
    let is_first = self.builder.eq(last_i64, sentinel);

    let delta_alloca = self.builder.alloca(IrType::I64);
    let first_block = self.builder.create_block("log.delta.first");
    let else_block = self.builder.create_block("log.delta.else");
    let delta_merge = self.builder.create_block("log.delta.merge");
    self.builder.cond_br(is_first, first_block, else_block);

    self.builder.position_at(first_block);
    let zero = self.builder.const_int(IrType::I64, 0);
    self.builder.store(zero, delta_alloca);
    self.builder.br(delta_merge);

    self.builder.position_at(else_block);
    // Signed subtraction: current - last. Non-negative in the normal case; a race
    // can make it negative.
    let delta_ns = self.builder.sub(current_i64, last_i64, IrType::I64);
    let delta_us = self.builder.round_half_away_from_zero(delta_ns, 1000);
    self.builder.store(delta_us, delta_alloca);
    self.builder.br(delta_merge);

    self.builder.position_at(delta_merge);
    self.builder.load(delta_alloca, IrType::I64)
  }

  /// Create the hidden "last log uptime" global once, if not already present.
  fn ensure_log_delta_global(&mut self) {
    if self
      .builder
      .module()
      .global_id(LOG_LAST_UPTIME_GLOBAL)
      .is_some()
    {
      return;
    }
    let gid = self
      .builder
      .add_global(LOG_LAST_UPTIME_GLOBAL, IrType::U64, Linkage::Internal);
    self.builder.set_global_init(gid, Constant::Uint(u64::MAX));
  }

  /// Convert an arbitrary message expression into a text value for concatenation,
  /// reusing the string-literal embedding machinery (handles text, numerics,
  /// arrays, enums, and embedded values uniformly).
  fn message_to_text(&mut self, value: &Expr, location: &SourceLocation) -> ValueId {
    let lit = StringLiteral {
      parts: vec![StringPart::EmbeddedValue(Box::new(value.clone()))],
      location: location.clone(),
    };
    self.generate_string_literal(&lit)
  }

  /// Build the debug suffix (type + source + runtime timestamp) as a text value.
  fn debug_suffix_value(&mut self, location: &SourceLocation, type_label: Option<&str>) -> ValueId {
    let before = match type_label {
      Some(label) => format!(
        "{} as {}  ({}:{}, ",
        self.a_rst_bold(),
        label,
        location.source_file,
        location.line
      ),
      None => format!(
        "{}  ({}:{}, ",
        self.a_rst_bold(),
        location.source_file,
        location.line
      ),
    };
    let after = format!("){}", self.a_reset());

    let before_val = self.builder.const_string(before);
    let ts_expr = self.timestamp_expr(location.clone());
    let ts_val = self.generate_expr(&ts_expr);
    let after_val = self.builder.const_string(after);

    let tmp = self.builder.concat(before_val, ts_val);
    self.builder.concat(tmp, after_val)
  }

  /// Strip the source-syntax angle brackets from a unit string so output paths
  /// use the bare form (`"unit": "m"`, `in m`, `#unit of` → `m`).
  fn bare_unit_text(unit: &str) -> String {
    let trimmed = unit.trim();
    if let Some(inner) = trimmed.strip_prefix('<')
      && let Some(bare) = inner.strip_suffix('>')
    {
      bare.to_string()
    } else {
      trimmed.to_string()
    }
  }

  /// Pack the current spec's flags and computed parameters as `u32` arguments.
  fn format_spec_args(&mut self, spec: &FormatSpecIr) -> Vec<ValueId> {
    let flags = match spec.flags {
      FormatFlagsIr::Const(flags) => self.builder.const_uint(IrType::U32, flags as u64),
      FormatFlagsIr::Value(value) => value,
    };
    let opt = |this: &mut Self, value: Option<ValueId>| match value {
      Some(value) => value,
      None => this.builder.const_uint(IrType::U32, 0),
    };
    let width = opt(self, spec.width);
    let places = opt(self, spec.places);
    let significant = opt(self, spec.significant);
    let limit = opt(self, spec.limit);
    let group = opt(self, spec.group);
    vec![flags, width, places, significant, limit, group]
  }

  /// Evaluate an optional debug format clause into the active spec.
  fn apply_format_clause(&mut self, clause: Option<&FormatClause>) {
    self.format_spec = match clause {
      Some(clause) => Self::unwrap_or_panic(self.format_spec_from_clause(clause), "format clause"),
      None => FormatSpecIr::default_spec(),
    };
  }

  /// Evaluate a clause's modifier operands once, left to right, into a spec.
  fn format_spec_from_clause(&mut self, clause: &FormatClause) -> CompileResult<FormatSpecIr> {
    let mut spec = FormatSpecIr::default_spec();
    let mut flags = 0u32;
    for modifier in &clause.modifiers {
      let u32_operand = |this: &mut Self, expr: &Expr| -> CompileResult<ValueId> {
        let value = this.try_generate_expr_with_resolved_type(expr, Some(&IrType::U32))?;
        let ty = this.get_value_type(value);
        if ty != IrType::U32 {
          ice!(
            "format modifier operand was generated as {:?}, expected u32",
            ty
          );
        }
        Ok(value)
      };
      match &modifier.kind {
        FormatModifierKind::Width(expr) => {
          spec.width = Some(Self::unwrap_or_panic(
            u32_operand(self, expr),
            "width operand",
          ));
        }
        FormatModifierKind::Places(expr) => {
          flags |= HAS_PLACES_BIT;
          spec.places = Some(Self::unwrap_or_panic(
            u32_operand(self, expr),
            "places operand",
          ));
        }
        FormatModifierKind::Significant(expr) => {
          flags |= HAS_SIGNIFICANT_BIT;
          spec.significant = Some(Self::unwrap_or_panic(
            u32_operand(self, expr),
            "significant operand",
          ));
        }
        FormatModifierKind::Limit(expr) => {
          flags |= HAS_LIMIT_BIT;
          spec.limit = Some(Self::unwrap_or_panic(
            u32_operand(self, expr),
            "limit operand",
          ));
        }
        FormatModifierKind::Group(expr) => {
          flags |= HAS_GROUP_BIT;
          spec.group = Some(Self::unwrap_or_panic(
            u32_operand(self, expr),
            "group operand",
          ));
        }
        FormatModifierKind::Summary => {
          flags |= SUMMARY_BIT;
        }
        FormatModifierKind::Padding(mode) => {
          if matches!(mode, PaddingMode::Zeros) {
            flags |= PADDING_ZEROS_BIT;
          }
        }
        FormatModifierKind::Sign(mode) => {
          let code: u32 = match mode {
            SignMode::Plus => 1,
            SignMode::Space => 2,
          };
          flags |= code << SIGN_SHIFT;
        }
        FormatModifierKind::Alignment(mode) => {
          let code: u32 = match mode {
            AlignmentMode::Left => 1,
            AlignmentMode::Right => 2,
            AlignmentMode::Center => 3,
          };
          flags |= code << ALIGN_SHIFT;
        }
        FormatModifierKind::Kind(kind) => {
          let code: u32 = match kind {
            FormatKind::Decimal => 1,
            FormatKind::Hexadecimal => 2,
            FormatKind::Octal => 3,
            FormatKind::Binary => 4,
            FormatKind::Scientific => 5,
          };
          flags = (flags & !0b111) | code;
        }
      }
    }
    spec.flags = FormatFlagsIr::Const(flags);
    Ok(spec)
  }

  /// Call a generated enum dispatch formatter, forwarding the current spec.
  fn enum_format_call(&mut self, dispatch_name: &str, enum_ptr: ValueId) -> ValueId {
    let spec = self.format_spec;
    let mut args = vec![enum_ptr];
    args.extend(self.format_spec_args(&spec));
    self
      .builder
      .call_named(dispatch_name, args, IrType::struct_ref("text"))
  }

  /// Call one of the scalar formatting hooks with the current spec.
  fn call_format_scalar(&mut self, name: &str, value_args: Vec<ValueId>) -> ValueId {
    let spec = self.format_spec;
    let mut args = value_args;
    args.extend(self.format_spec_args(&spec));
    self
      .builder
      .call_named(name, args, IrType::struct_ref("text"))
  }

  /// Format a signed/unsigned integer value with the current spec.
  fn call_format_int(&mut self, value: ValueId, value_type: &IrType) -> ValueId {
    match value_type {
      IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64 => {
        let extended = if *value_type == IrType::I64 {
          value
        } else {
          self.builder.sext(value, IrType::I64)
        };
        self.call_format_scalar("__lale_format_i64", vec![extended])
      }
      IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 => {
        let extended = if *value_type == IrType::U64 {
          value
        } else {
          self.builder.zext(value, IrType::U64)
        };
        self.call_format_scalar("__lale_format_u64", vec![extended])
      }
      other => ice!("format integer called with non-integer type {:?}", other),
    }
  }

  /// Format a float value with the current spec.
  fn call_format_float(&mut self, value: ValueId, value_type: &IrType) -> ValueId {
    let f64_value = if *value_type == IrType::F64 {
      value
    } else {
      self.builder.fp_ext(value, IrType::F64)
    };
    self.call_format_scalar("__lale_format_f64", vec![f64_value])
  }

  /// Format a boolean value with the current spec.
  fn call_format_bool(&mut self, value: ValueId) -> ValueId {
    self.call_format_scalar("__lale_format_bool", vec![value])
  }

  /// Format a character value with the current spec.
  fn call_format_char(&mut self, value: ValueId, value_type: &IrType) -> ValueId {
    let code = if *value_type == IrType::U32 {
      value
    } else {
      self.builder.bitcast(value, IrType::U32)
    };
    self.call_format_scalar("__lale_format_char", vec![code])
  }

  /// Format a byte value with the current spec.
  fn call_format_byte(&mut self, value: ValueId) -> ValueId {
    self.call_format_scalar("__lale_format_byte", vec![value])
  }

  /// Format a raw pointer address with the current spec (debug only).
  fn call_format_pointer(&mut self, value: ValueId) -> ValueId {
    let address = self.builder.bitcast(value, IrType::U64);
    self.call_format_scalar("__lale_format_pointer", vec![address])
  }

  /// Normalize a text value (in-register or pointer to text) to an in-register
  /// `text` struct.
  fn text_value_for_format(&mut self, value: ValueId) -> ValueId {
    match self.get_value_type(value) {
      IrType::Ptr(inner) if matches!(inner.as_ref(), IrType::Struct { name } if name == "text") => {
        self.builder.load(value, IrType::struct_ref("text"))
      }
      _ => value,
    }
  }

  /// Format a text value with the current spec.
  fn call_format_text_value(&mut self, value: ValueId) -> ValueId {
    let text_value = self.text_value_for_format(value);
    self.call_format_scalar("__lale_format_text", vec![text_value])
  }

  /// Format the layout-only text of a placeholder value (used by `summary`).
  /// The incoming placeholder text is consumed and released.
  fn call_format_text_layout(&mut self, value: ValueId) -> ValueId {
    let saved = self.format_spec;
    self.format_spec.flags = match saved.flags {
      FormatFlagsIr::Const(flags) => {
        FormatFlagsIr::Const(flags | crate::output_format::PLACEHOLDER_ALIGN_BIT)
      }
      FormatFlagsIr::Value(flags) => {
        let mask = self.builder.const_uint(
          IrType::U32,
          crate::output_format::PLACEHOLDER_ALIGN_BIT as u64,
        );
        FormatFlagsIr::Value(self.builder.bit_or(flags, mask, IrType::U32))
      }
    };
    let formatted = self.call_format_text_value(value);
    self.format_spec = saved;
    self.emit_register_text_destroy(value, &IrType::struct_ref("text"));
    formatted
  }

  /// Normalize a binary value to an in-register `binary` struct.
  fn binary_value_for_format(&mut self, value: ValueId) -> ValueId {
    match self.get_value_type(value) {
      IrType::Ptr(inner) if matches!(inner.as_ref(), IrType::Struct { name } if name == "binary") => {
        self.builder.load(value, IrType::struct_ref("binary"))
      }
      _ => value,
    }
  }

  /// Convert a flag specification to an IR `u32` value.
  fn format_flags_value(&mut self, flags: FormatFlagsIr) -> ValueId {
    match flags {
      FormatFlagsIr::Const(flags) => self.builder.const_uint(IrType::U32, flags as u64),
      FormatFlagsIr::Value(value) => value,
    }
  }

  fn call_format_binary_hex_value(&mut self, value: ValueId) -> ValueId {
    let binary = self.binary_value_for_format(value);
    self.call_format_scalar("__lale_format_binary", vec![binary])
  }

  /// Format a binary value with the current spec (hex, or `summary` placeholder).
  fn call_format_binary_value(&mut self, value: ValueId) -> ValueId {
    let spec = self.format_spec;
    match spec.summary_state() {
      Some(true) => {
        let label = self.format_binary_placeholder(value);
        self.call_format_text_layout(label)
      }
      Some(false) => self.call_format_binary_hex_value(value),
      None => {
        let flags = self.format_flags_value(spec.flags);
        let mask = self.builder.const_uint(IrType::U32, SUMMARY_BIT as u64);
        let bits = self.builder.bit_and(flags, mask, IrType::U32);
        let zero = self.builder.const_uint(IrType::U32, 0);
        let is_summary = self.builder.ne(bits, zero);
        let result = self.builder.alloca(IrType::struct_ref("text"));
        let summary_block = self.builder.create_block("fmt.binary.summary");
        let hex_block = self.builder.create_block("fmt.binary.hex");
        let done = self.builder.create_block("fmt.binary.done");
        self.builder.cond_br(is_summary, summary_block, hex_block);
        self.builder.position_at(summary_block);
        let label = self.format_binary_placeholder(value);
        let text = self.call_format_text_layout(label);
        self.builder.store(text, result);
        self.builder.br(done);
        self.builder.position_at(hex_block);
        let hex = self.call_format_binary_hex_value(value);
        self.builder.store(hex, result);
        self.builder.br(done);
        self.builder.position_at(done);
        self.builder.load(result, IrType::struct_ref("text"))
      }
    }
  }

  /// Quote rendered text unless the active format spec requests `summary`
  /// (whose placeholder is unquoted inside composites).
  fn quote_text_unless_summary(&mut self, value: ValueId) -> ValueId {
    let spec = self.format_spec;
    match spec.summary_state() {
      Some(true) => value,
      Some(false) => self.quote_plain_text(value),
      None => {
        let flags = self.format_flags_value(spec.flags);
        let mask = self.builder.const_uint(IrType::U32, SUMMARY_BIT as u64);
        let bits = self.builder.bit_and(flags, mask, IrType::U32);
        let zero = self.builder.const_uint(IrType::U32, 0);
        let is_summary = self.builder.ne(bits, zero);
        let result = self.builder.alloca(IrType::struct_ref("text"));
        let plain_block = self.builder.create_block("fmt.quote.plain");
        let quote_block = self.builder.create_block("fmt.quote.quote");
        let done = self.builder.create_block("fmt.quote.done");
        self.builder.cond_br(is_summary, plain_block, quote_block);
        self.builder.position_at(plain_block);
        self.builder.store(value, result);
        self.builder.br(done);
        self.builder.position_at(quote_block);
        let quoted = self.quote_plain_text(value);
        self.builder.store(quoted, result);
        self.builder.br(done);
        self.builder.position_at(done);
        self.builder.load(result, IrType::struct_ref("text"))
      }
    }
  }

  /// Escape a text value for a composite/debug text field (quotes,
  /// backslashes, and control characters).
  fn escape_text_field_value(&mut self, value: ValueId) -> ValueId {
    let text_value = self.text_value_for_format(value);
    self.builder.call_named(
      "__lale_escape_text_field",
      vec![text_value],
      IrType::struct_ref("text"),
    )
  }

  /// Begin an output-formatting operation that may print binary placeholders.
  /// The outermost operation resets the per-print label state; nested
  /// formatters share it.
  fn begin_binary_format(&mut self) {
    if self.binary_format_depth == 0 && self.has_binary_format_globals() {
      self.reset_binary_format_state();
    }
    self.binary_format_depth += 1;
  }

  /// End an output-formatting operation; the outermost one releases the dedup
  /// table and resets the per-print state.
  fn end_binary_format(&mut self) {
    if self.binary_format_depth == 0 {
      return;
    }
    self.binary_format_depth -= 1;
    if self.binary_format_depth == 0 && self.has_binary_format_globals() {
      self.release_binary_format_state();
    }
  }

  /// Names of the module globals holding the per-print binary label state.
  fn binary_format_global_names() -> [&'static str; 4] {
    [
      "__lale_bin_fmt_next",
      "__lale_bin_fmt_count",
      "__lale_bin_fmt_cap",
      "__lale_bin_fmt_entries",
    ]
  }

  /// Whether the binary label state globals have been created in this module.
  fn has_binary_format_globals(&self) -> bool {
    let names = Self::binary_format_global_names();
    self.builder.module().global_by_name(names[0]).is_some()
  }

  /// Create the binary label state globals once per module.
  fn ensure_binary_format_globals(&mut self) {
    if self.has_binary_format_globals() {
      return;
    }
    let [next, count, cap, entries] = Self::binary_format_global_names();
    for name in [next, count, cap] {
      let id = self
        .builder
        .add_global(name, IrType::U64, Linkage::Internal);
      self.builder.set_global_init(id, Constant::Uint(0));
    }
    let entries_id = self
      .builder
      .add_global(entries, IrType::raw_ptr(), Linkage::Internal);
    self.builder.set_global_init(entries_id, Constant::Null);
  }

  /// Store an empty binary label state into the globals.
  fn reset_binary_format_state(&mut self) {
    let [next, count, cap, entries] = Self::binary_format_global_names();
    let zero = self.builder.const_uint(IrType::U64, 0);
    let null = self.builder.const_null();
    for name in [next, count, cap] {
      let addr = self.builder.global_addr_by_name(name);
      self.builder.store(zero, addr);
    }
    let entries_addr = self.builder.global_addr_by_name(entries);
    self.builder.store(null, entries_addr);
  }

  /// Release the dedup table and the payload copies it owns, then clear the
  /// state. Done by a generated helper so nested lexical scopes do not inline
  /// a loop at every call site.
  fn release_binary_format_state(&mut self) {
    if !self.has_binary_format_globals() {
      return;
    }
    self.ensure_binary_release_helper();
    self
      .builder
      .call_named("__lale_binary_release", vec![], IrType::Void);
  }

  /// Return a fresh `text` label for a binary value: `binary object N (M bytes)`.
  ///
  /// Labels are numbered per output operation in first-encounter order, and
  /// equal byte contents reuse the first label through content-based dedup
  /// (T-059).
  fn format_binary_placeholder(&mut self, value: ValueId) -> ValueId {
    let binary_value = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
      self.builder.load(value, IrType::struct_ref("binary"))
    } else {
      value
    };
    let data_ptr = self
      .builder
      .extract_field(binary_value, "binary", 0, IrType::raw_ptr());
    let bytes = self
      .builder
      .extract_field(binary_value, "binary", 1, IrType::U64);
    self.ensure_binary_label_helper();
    self.builder.call_named(
      "__lale_binary_label",
      vec![data_ptr, bytes],
      IrType::struct_ref("text"),
    )
  }

  /// Generate the reusable helper that assigns a binary placeholder label and
  /// performs content-based dedup for the current output operation.
  fn ensure_binary_label_helper(&mut self) {
    if self
      .builder
      .module()
      .func_id("__lale_binary_label")
      .is_some()
    {
      return;
    }
    self.ensure_binary_format_globals();
    let prev_func = self.builder.get_current_func();
    let prev_block = self.builder.get_current_block();
    self._start_function(
      "__lale_binary_label",
      IrType::struct_ref("text"),
      Linkage::Internal,
    );
    self.push_scope();
    let data_ptr = self.builder.add_param("data_ptr", IrType::raw_ptr(), None);
    let bytes = self.builder.add_param("bytes", IrType::U64, None);

    let [next_global, count_global, cap_global, entries_global] =
      Self::binary_format_global_names();
    let zero = self.builder.const_uint(IrType::U64, 0);
    let one = self.builder.const_uint(IrType::U64, 1);
    let entry_stride = self.builder.const_uint(IrType::U64, 16);
    let eight = self.builder.const_uint(IrType::U64, 8);
    let next_addr = self.builder.global_addr_by_name(next_global);
    let count_addr = self.builder.global_addr_by_name(count_global);
    let cap_addr = self.builder.global_addr_by_name(cap_global);
    let entries_addr = self.builder.global_addr_by_name(entries_global);

    let search_index = self.builder.alloca(IrType::U64);
    self.builder.store(zero, search_index);
    let result_index = self.builder.alloca(IrType::U64);
    self.builder.store(zero, result_index);
    let new_cap_slot = self.builder.alloca(IrType::U64);
    self.builder.store(zero, new_cap_slot);
    let new_buffer_slot = self.builder.alloca(IrType::raw_ptr());
    let null = self.builder.const_null();
    self.builder.store(null, new_buffer_slot);
    let payload_copy_slot = self.builder.alloca(IrType::raw_ptr());
    self.builder.store(null, payload_copy_slot);
    let payload_copy_index = self.builder.alloca(IrType::U64);
    self.builder.store(zero, payload_copy_index);
    let equal_slot = self.builder.alloca(IrType::Bool);
    let initial_equal = self.builder.const_bool(true);
    self.builder.store(initial_equal, equal_slot);
    let copy_index = self.builder.alloca(IrType::U64);
    self.builder.store(zero, copy_index);

    let search_header = self.builder.create_block("binfmt.search.header");
    let search_body = self.builder.create_block("binfmt.search.body");
    let compare_header = self.builder.create_block("binfmt.compare.header");
    let compare_body = self.builder.create_block("binfmt.compare.body");
    let compare_mismatch = self.builder.create_block("binfmt.compare.mismatch");
    let compare_inc = self.builder.create_block("binfmt.compare.inc");
    let compare_check = self.builder.create_block("binfmt.compare.check");
    let search_next = self.builder.create_block("binfmt.search.next");
    let found = self.builder.create_block("binfmt.found");
    let not_found = self.builder.create_block("binfmt.notfound");
    let grow_check = self.builder.create_block("binfmt.grow.check");
    let grow_init = self.builder.create_block("binfmt.grow.init");
    let grow_double = self.builder.create_block("binfmt.grow.double");
    let grow_alloc = self.builder.create_block("binfmt.grow.alloc");
    let copy_check = self.builder.create_block("binfmt.copy.check");
    let copy_body = self.builder.create_block("binfmt.copy.body");
    let copy_done = self.builder.create_block("binfmt.copy.done");
    let free_old = self.builder.create_block("binfmt.free.old");
    let after_free = self.builder.create_block("binfmt.after.free");
    let store_entry = self.builder.create_block("binfmt.store.entry");
    let alloc_payload = self.builder.create_block("binfmt.payload.alloc");
    let payload_copy_check = self.builder.create_block("binfmt.payload.check");
    let payload_copy_body = self.builder.create_block("binfmt.payload.body");
    let store_after_copy = self.builder.create_block("binfmt.store.after.copy");
    let done = self.builder.create_block("binfmt.done");

    self.builder.br(search_header);

    self.builder.position_at(search_header);
    let current_index = self.builder.load(search_index, IrType::U64);
    let count = self.builder.load(count_addr, IrType::U64);
    let has_more = self.builder.lt(current_index, count);
    self.builder.cond_br(has_more, search_body, not_found);

    self.builder.position_at(search_body);
    let entries = self.builder.load(entries_addr, IrType::raw_ptr());
    let offset = self.builder.mul(current_index, entry_stride, IrType::U64);
    let entry_addr = self.builder.add(entries, offset, IrType::raw_ptr());
    let entry_bytes_addr = self.builder.add(entry_addr, eight, IrType::raw_ptr());
    let entry_ptr = self.builder.load(entry_addr, IrType::raw_ptr());
    let entry_bytes = self.builder.load(entry_bytes_addr, IrType::U64);
    let same_size = self.builder.eq(entry_bytes, bytes);
    self.builder.cond_br(same_size, compare_header, search_next);

    self.builder.position_at(compare_header);
    let cmp_index = self.builder.load(copy_index, IrType::U64);
    let cmp_more = self.builder.lt(cmp_index, bytes);
    self.builder.cond_br(cmp_more, compare_body, compare_check);

    self.builder.position_at(compare_body);
    let left_addr = self.builder.add(data_ptr, cmp_index, IrType::raw_ptr());
    let right_addr = self.builder.add(entry_ptr, cmp_index, IrType::raw_ptr());
    let left_byte = self.builder.load(left_addr, IrType::U8);
    let right_byte = self.builder.load(right_addr, IrType::U8);
    let same_byte = self.builder.eq(left_byte, right_byte);
    self
      .builder
      .cond_br(same_byte, compare_inc, compare_mismatch);

    self.builder.position_at(compare_mismatch);
    let false_value = self.builder.const_bool(false);
    self.builder.store(false_value, equal_slot);
    self.builder.br(compare_check);

    self.builder.position_at(compare_inc);
    let next_cmp = self.builder.add(cmp_index, one, IrType::U64);
    self.builder.store(next_cmp, copy_index);
    self.builder.br(compare_header);

    self.builder.position_at(compare_check);
    let is_equal = self.builder.load(equal_slot, IrType::Bool);
    self.builder.cond_br(is_equal, found, search_next);

    self.builder.position_at(search_next);
    let next_index = self.builder.add(current_index, one, IrType::U64);
    self.builder.store(next_index, search_index);
    let reset_equal = self.builder.const_bool(true);
    self.builder.store(reset_equal, equal_slot);
    let reset_cmp = self.builder.const_uint(IrType::U64, 0);
    self.builder.store(reset_cmp, copy_index);
    self.builder.br(search_header);

    self.builder.position_at(found);
    let found_index = self.builder.load(search_index, IrType::U64);
    self.builder.store(found_index, result_index);
    self.builder.br(done);

    self.builder.position_at(not_found);
    let next_number = self.builder.load(next_addr, IrType::U64);
    self.builder.store(next_number, result_index);
    let following = self.builder.add(next_number, one, IrType::U64);
    self.builder.store(following, next_addr);
    let count = self.builder.load(count_addr, IrType::U64);
    let capacity = self.builder.load(cap_addr, IrType::U64);
    let is_full = self.builder.eq(count, capacity);
    self.builder.cond_br(is_full, grow_check, store_entry);

    self.builder.position_at(grow_check);
    let cap_is_zero = self.builder.eq(capacity, zero);
    self.builder.cond_br(cap_is_zero, grow_init, grow_double);

    self.builder.position_at(grow_init);
    let initial_cap = self.builder.const_uint(IrType::U64, 8);
    self.builder.store(initial_cap, new_cap_slot);
    self.builder.br(grow_alloc);

    self.builder.position_at(grow_double);
    let double_const = self.builder.const_uint(IrType::U64, 2);
    let doubled = self.builder.mul(capacity, double_const, IrType::U64);
    self.builder.store(doubled, new_cap_slot);
    self.builder.br(grow_alloc);

    self.builder.position_at(grow_alloc);
    let new_cap = self.builder.load(new_cap_slot, IrType::U64);
    let table_bytes = self.builder.mul(new_cap, entry_stride, IrType::U64);
    let raw_buffer =
      self
        .builder
        .call_named("__lale_malloc_u64", vec![table_bytes], IrType::raw_ptr());
    self.builder.store(raw_buffer, new_buffer_slot);
    let reset_copy = self.builder.const_uint(IrType::U64, 0);
    self.builder.store(reset_copy, copy_index);
    self.builder.br(copy_check);

    self.builder.position_at(copy_check);
    let count = self.builder.load(count_addr, IrType::U64);
    let total_bytes = self.builder.mul(count, entry_stride, IrType::U64);
    let copy_pos = self.builder.load(copy_index, IrType::U64);
    let needs_copy = self.builder.lt(copy_pos, total_bytes);
    self.builder.cond_br(needs_copy, copy_body, copy_done);

    self.builder.position_at(copy_body);
    let old_entries = self.builder.load(entries_addr, IrType::raw_ptr());
    let old_addr = self.builder.add(old_entries, copy_pos, IrType::raw_ptr());
    let new_buffer = self.builder.load(new_buffer_slot, IrType::raw_ptr());
    let new_addr = self.builder.add(new_buffer, copy_pos, IrType::raw_ptr());
    let copy_byte = self.builder.load(old_addr, IrType::U8);
    self.builder.store(copy_byte, new_addr);
    let next_copy = self.builder.add(copy_pos, one, IrType::U64);
    self.builder.store(next_copy, copy_index);
    self.builder.br(copy_check);

    self.builder.position_at(copy_done);
    let count = self.builder.load(count_addr, IrType::U64);
    let has_old_table = self.builder.gt(count, zero);
    self.builder.cond_br(has_old_table, free_old, after_free);

    self.builder.position_at(free_old);
    let old_table = self.builder.load(entries_addr, IrType::raw_ptr());
    self
      .builder
      .call_void_named("__lale_free_pointer", vec![old_table]);
    self.builder.br(after_free);

    self.builder.position_at(after_free);
    let allocated = self.builder.load(new_buffer_slot, IrType::raw_ptr());
    self.builder.store(allocated, entries_addr);
    let new_cap = self.builder.load(new_cap_slot, IrType::U64);
    self.builder.store(new_cap, cap_addr);
    self.builder.br(store_entry);

    self.builder.position_at(store_entry);
    let has_payload = self.builder.gt(bytes, zero);
    self
      .builder
      .cond_br(has_payload, alloc_payload, store_after_copy);

    self.builder.position_at(alloc_payload);
    let payload_copy = self
      .builder
      .call_named("__lale_malloc_u64", vec![bytes], IrType::raw_ptr());
    self.builder.store(payload_copy, payload_copy_slot);
    let copy_reset = self.builder.const_uint(IrType::U64, 0);
    self.builder.store(copy_reset, payload_copy_index);
    self.builder.br(payload_copy_check);

    self.builder.position_at(payload_copy_check);
    let copy_pos = self.builder.load(payload_copy_index, IrType::U64);
    let needs_payload_copy = self.builder.lt(copy_pos, bytes);
    self
      .builder
      .cond_br(needs_payload_copy, payload_copy_body, store_after_copy);

    self.builder.position_at(payload_copy_body);
    let source_addr = self.builder.add(data_ptr, copy_pos, IrType::raw_ptr());
    let source_byte = self.builder.load(source_addr, IrType::U8);
    let destination_base = self.builder.load(payload_copy_slot, IrType::raw_ptr());
    let destination_addr = self
      .builder
      .add(destination_base, copy_pos, IrType::raw_ptr());
    self.builder.store(source_byte, destination_addr);
    let next_pos = self.builder.add(copy_pos, one, IrType::U64);
    self.builder.store(next_pos, payload_copy_index);
    self.builder.br(payload_copy_check);

    self.builder.position_at(store_after_copy);
    let count = self.builder.load(count_addr, IrType::U64);
    let entries = self.builder.load(entries_addr, IrType::raw_ptr());
    let offset = self.builder.mul(count, entry_stride, IrType::U64);
    let entry_addr = self.builder.add(entries, offset, IrType::raw_ptr());
    let entry_bytes_addr = self.builder.add(entry_addr, eight, IrType::raw_ptr());
    let stored_payload = self.builder.load(payload_copy_slot, IrType::raw_ptr());
    self.builder.store(stored_payload, entry_addr);
    self.builder.store(bytes, entry_bytes_addr);
    let new_count = self.builder.add(count, one, IrType::U64);
    self.builder.store(new_count, count_addr);
    self.builder.br(done);

    self.builder.position_at(done);
    let number_index = self.builder.load(result_index, IrType::U64);
    let display_number = self.builder.add(number_index, one, IrType::U64);
    let number_text = self.builder.call_named(
      "__lale_u64_to_str_u64",
      vec![display_number],
      IrType::struct_ref("text"),
    );
    let bytes_text = self.builder.call_named(
      "__lale_u64_to_str_u64",
      vec![bytes],
      IrType::struct_ref("text"),
    );
    let prefix = self.builder.const_string("binary object ");
    let open_size = self.builder.const_string(" (");
    let close_size = self.builder.const_string(" bytes)");
    let label = self.builder.concat(prefix, number_text);
    let label = self.builder.concat(label, open_size);
    let label = self.builder.concat(label, bytes_text);
    let label = self.builder.concat(label, close_size);
    self.emit_auto_free();
    self.builder.ret(label);

    self.pop_scope();
    self.builder.set_current_func(prev_func);
    self.builder.set_current_block(prev_block);
    self.ensure_binary_release_helper();
  }

  /// Generate the helper that releases the per-print binary dedup table and its
  /// copied payloads, then resets the state globals.
  fn ensure_binary_release_helper(&mut self) {
    if self
      .builder
      .module()
      .func_id("__lale_binary_release")
      .is_some()
    {
      return;
    }
    self.ensure_binary_format_globals();
    let prev_func = self.builder.get_current_func();
    let prev_block = self.builder.get_current_block();
    self._start_function("__lale_binary_release", IrType::Void, Linkage::Internal);
    self.push_scope();

    let [next_global, count_global, cap_global, entries_global] =
      Self::binary_format_global_names();
    let next_addr = self.builder.global_addr_by_name(next_global);
    let count_addr = self.builder.global_addr_by_name(count_global);
    let cap_addr = self.builder.global_addr_by_name(cap_global);
    let entries_addr = self.builder.global_addr_by_name(entries_global);
    let zero = self.builder.const_uint(IrType::U64, 0);
    let one = self.builder.const_uint(IrType::U64, 1);
    let entry_stride = self.builder.const_uint(IrType::U64, 16);
    let eight = self.builder.const_uint(IrType::U64, 8);
    let null = self.builder.const_null();

    let index_slot = self.builder.alloca(IrType::U64);
    self.builder.store(zero, index_slot);
    let header = self.builder.create_block("binrel.header");
    let body = self.builder.create_block("binrel.body");
    let free_payload = self.builder.create_block("binrel.free.payload");
    let next = self.builder.create_block("binrel.next");
    let after_payloads = self.builder.create_block("binrel.after.payloads");
    let free_table = self.builder.create_block("binrel.free.table");
    let reset = self.builder.create_block("binrel.reset");

    self.builder.br(header);
    self.builder.position_at(header);
    let count = self.builder.load(count_addr, IrType::U64);
    let index = self.builder.load(index_slot, IrType::U64);
    let more = self.builder.lt(index, count);
    self.builder.cond_br(more, body, after_payloads);

    self.builder.position_at(body);
    let entries = self.builder.load(entries_addr, IrType::raw_ptr());
    let offset = self.builder.mul(index, entry_stride, IrType::U64);
    let entry_addr = self.builder.add(entries, offset, IrType::raw_ptr());
    let entry_bytes_addr = self.builder.add(entry_addr, eight, IrType::raw_ptr());
    let entry_bytes = self.builder.load(entry_bytes_addr, IrType::U64);
    let has_bytes = self.builder.gt(entry_bytes, zero);
    self.builder.cond_br(has_bytes, free_payload, next);

    self.builder.position_at(free_payload);
    let payload = self.builder.load(entry_addr, IrType::raw_ptr());
    self
      .builder
      .call_void_named("__lale_free_pointer", vec![payload]);
    self.builder.br(next);

    self.builder.position_at(next);
    let index = self.builder.load(index_slot, IrType::U64);
    let following = self.builder.add(index, one, IrType::U64);
    self.builder.store(following, index_slot);
    self.builder.br(header);

    self.builder.position_at(after_payloads);
    let capacity = self.builder.load(cap_addr, IrType::U64);
    let has_table = self.builder.gt(capacity, zero);
    self.builder.cond_br(has_table, free_table, reset);

    self.builder.position_at(free_table);
    let table = self.builder.load(entries_addr, IrType::raw_ptr());
    self
      .builder
      .call_void_named("__lale_free_pointer", vec![table]);
    self.builder.br(reset);

    self.builder.position_at(reset);
    self.builder.store(zero, next_addr);
    self.builder.store(zero, count_addr);
    self.builder.store(zero, cap_addr);
    self.builder.store(null, entries_addr);
    self.emit_auto_free();
    self.builder.ret_void();

    self.pop_scope();
    self.builder.set_current_func(prev_func);
    self.builder.set_current_block(prev_block);
  }

  /// Generate code for a debug statement: `debug expr` → stderr with label, timestamp, and type.
  /// In release mode (is_debug = false), emits nothing.
  fn generate_debug(&mut self, debug: &DebugStmt) {
    let saved_spec = self.format_spec;
    self.format_spec = FormatSpecIr::default_spec();
    self.begin_binary_format();
    self.generate_debug_inner(debug);
    self.end_binary_format();
    self.format_spec = saved_spec;
  }

  fn generate_debug_inner(&mut self, debug: &DebugStmt) {
    if !self.is_debug {
      return;
    }

    // A format clause on the debug operand is a conversion to text carrying the
    // clause. Unwrap it here so the label and metadata describe the source
    // value, while the clause's spec is evaluated after the value.
    let (value_expr, format_clause): (&Expr, Option<&FormatClause>) = match &debug.value {
      Expr::Conversion(conv)
        if conv.format.is_some()
          && TypeInference::type_name_to_string(&conv.target_type) == "text" =>
      {
        (conv.operand.as_ref(), conv.format.as_ref())
      }
      other => (other, None),
    };

    // Compute the expression type and unit at compile time
    let expr_type = self.lookup_expr_type(value_expr);
    let expr_unit = self.lookup_expr_unit(value_expr);
    let bare_unit = match expr_unit.as_deref() {
      Some(unit) => Self::bare_unit_text(unit),
      None => String::new(),
    };
    let type_label = if bare_unit.is_empty() {
      expr_type.clone()
    } else {
      format!("{} in {}", expr_type, bare_unit)
    };

    // Convert the expression type string to IrType for resolved type threading.
    // "unknown" is a sentinel from lookup_expr_type — treat as no resolved type.
    let resolved_ir_type = if expr_type == "unknown" || expr_type.is_empty() {
      None
    } else {
      Some(self.type_string_to_ir_type(&expr_type))
    };

    // Check if the debug value is an enum type or enum variant type.
    // Enum types (e.g. "Color") are registered in self.enum_types.
    // Variant types (e.g. "Color__Red") contain "__" in their name.
    let is_enum_type = self.enum_types.contains(&expr_type);
    let is_enum_variant = expr_type.contains("__");

    if is_enum_type || is_enum_variant {
      // For enum types, resolved_ir_type must be Some (expr_type is a known enum name)
      let ir_type = resolved_ir_type.as_ref().unwrap_or_else(|| {
        ice!("debug: enum type '{}' not convertible to IrType", expr_type);
      });
      if is_enum_type && !is_enum_variant {
        // Enum type (e.g. "Color"): generate the value, take its address,
        // and call the dispatch function which reads the discriminant at runtime.
        let enum_val = self.generate_expr_with_resolved_type(value_expr, Some(ir_type));
        self.apply_format_clause(format_clause);
        let enum_type = ir_type.clone();
        let enum_alloc = self.builder.alloca(enum_type);
        self.builder.store(enum_val, enum_alloc);

        let dispatch_name = format!("__lale_enum_fmt_{}", expr_type);
        let dispatch_result = self.enum_format_call(&dispatch_name, enum_alloc);

        // Build the debug string: prefix + formatted_enum + suffix
        let prefix = self.builder.const_string(format!(
          "{}DEBUG: {} = {}",
          self.a_cyan(),
          debug.expr_text,
          self.a_bold()
        ));
        let suffix = self.debug_suffix_value(&debug.location, Some(&type_label));

        // Concat: prefix + dispatch_result + suffix
        let result = self.builder.concat(prefix, dispatch_result);
        let result = self.builder.concat(result, suffix);

        self.generate_output_text(result, false, self.diagnostic_dest());
        return;
      }

      // Variant type (e.g. "Color__Red"): existing code path
      {
        // Generate the variant value
        let variant_val = self.generate_expr_with_resolved_type(value_expr, Some(ir_type));
        self.apply_format_clause(format_clause);

        // Determine the variant type and call its formatter
        // Variant types are named like: Shape__Circle
        let helper_name = format!("__lale_enum_fmt_{}", expr_type);
        let variant_struct_type = self.type_string_to_ir_type(&expr_type);
        let variant_alloc = self.builder.alloca(variant_struct_type);
        self.builder.store(variant_val, variant_alloc);

        let helper_result = self.enum_format_call(&helper_name, variant_alloc);

        // Build the debug string parts manually
        // Build the debug string: prefix + formatted_enum + suffix
        let prefix = self.builder.const_string(format!(
          "{}DEBUG: {} = {}",
          self.a_cyan(),
          debug.expr_text,
          self.a_bold()
        ));
        let suffix = self.debug_suffix_value(&debug.location, Some(&type_label));

        // Concat: prefix + helper_result + suffix
        let result = self.builder.concat(prefix, helper_result);
        let result = self.builder.concat(result, suffix);

        self.generate_output_text(result, false, self.diagnostic_dest());
        return;
      } // end inner: variant type path
    }

    // A lexicon's debug form uses the agreed non-JSON shape, with field
    // metadata only for scalar values; composites keep their own typed shape
    // (T-059, LDP-0005 §3.7).
    if reference_lexicon_type_parts(&expr_type)
      .or_else(|| lexicon_type_parts(&expr_type))
      .is_some()
    {
      let (container, value_ty) = Self::unwrap_or_panic(
        self.generate_lexicon_receiver(value_expr, None),
        "lexicon debug receiver",
      );
      self.apply_format_clause(format_clause);
      let key_ty = IrType::struct_ref("text");
      let lex = self.format_lexicon_value(container, &key_ty, &value_ty, &bare_unit, true);
      let lex = self.as_text_value(lex);
      let prefix =
        self
          .builder
          .const_string(format!("{}DEBUG: {} = ", self.a_cyan(), debug.expr_text));
      let suffix = self.debug_suffix_value(&debug.location, None);
      let result = self.builder.concat(prefix, lex);
      let result = self.builder.concat(result, suffix);
      self.generate_output_text(result, false, self.diagnostic_dest());
      return;
    }

    // A dynamic array's debug form is §3.4's JSON: the element type and unit
    // appear once, with a `dimensions` list and the flat row-major values. A
    // reference reads through to its array target (LDP-0003 §3.1.4).
    if let Some((element, rank)) = resolved_ir_type.as_ref().and_then(Self::array_view) {
      // Resolve the descriptor's *address*: a stored array (a variable, a field,
      // a partial index) is read in place, and an rvalue is materialised in a
      // slot and registered as a statement temporary, so the end-of-statement
      // drain releases its payload. This is the same path `write` uses
      // (LDP-0003 §3.4, §3.1.2).
      let descriptor = Self::unwrap_or_panic(
        self.dynamic_array_storage(value_expr),
        "resolving dynamic-array storage for debug",
      )
      .map(|(address, _)| address);
      let descriptor = match descriptor {
        Some(address) => address,
        None => ice!("an array operand has no storage to debug"),
      };
      self.apply_format_clause(format_clause);
      let json = self.format_dynamic_array_json(descriptor, element, rank, &bare_unit);

      let prefix = self.builder.const_string(format!(
        "{}DEBUG: {} = {}",
        self.a_cyan(),
        debug.expr_text,
        self.a_bold()
      ));
      // The JSON already states the type once, so the suffix carries only the
      // source location and timestamp (as the struct debug path does).
      let suffix = self.debug_suffix_value(&debug.location, None);

      let result = self.builder.concat(prefix, json);
      let result = self.builder.concat(result, suffix);

      self.generate_output_text(result, false, self.diagnostic_dest());
      return;
    }

    // For composite (struct) types, generate JSON with type annotations directly
    // (bypass string embedding which omits types)
    let is_composite =
      self.type_layouts.contains_key(&expr_type) && expr_type != "text" && expr_type != "binary";

    if is_composite {
      // Generate the value and get the struct value
      let value = self.generate_expr_with_resolved_type(value_expr, resolved_ir_type.as_ref());
      self.apply_format_clause(format_clause);
      let json_result = self.generate_struct_json(value, &expr_type, true);

      // Build the debug output: prefix + json + suffix
      let prefix =
        self
          .builder
          .const_string(format!("{}DEBUG: {} = ", self.a_cyan(), debug.expr_text));
      let suffix = self.debug_suffix_value(&debug.location, None);

      let result = self.builder.concat(prefix, json_result);
      let result = self.builder.concat(result, suffix);

      self.generate_output_text(result, false, self.diagnostic_dest());
      return;
    }

    let value = self.generate_expr_with_resolved_type(value_expr, resolved_ir_type.as_ref());
    self.apply_format_clause(format_clause);
    let value_type = self.get_value_type(value);
    let value_text = self.format_value_piece(value, &value_type, &bare_unit, false, false);
    let value_text = self.as_text_value(value_text);
    let prefix = self.builder.const_string(format!(
      "{}DEBUG: {} = {}",
      self.a_cyan(),
      debug.expr_text,
      self.a_bold()
    ));
    let suffix_before = self.builder.const_string(format!(
      "{} as {}  ({}:{}, ",
      self.a_rst_bold(),
      type_label,
      debug.location.source_file,
      debug.location.line
    ));
    let ts_expr = self.timestamp_expr(debug.location.clone());
    let ts_val = self.generate_expr(&ts_expr);
    let suffix_after = self.builder.const_string(format!("){}", self.a_reset()));
    let result = self.builder.concat(prefix, value_text);
    let result = self.builder.concat(result, suffix_before);
    let result = self.builder.concat(result, ts_val);
    let result = self.builder.concat(result, suffix_after);
    self.generate_output_text(result, false, self.diagnostic_dest());
  }

  /// Shared implementation for stdout/stderr output.
  /// The string data and temporary newline allocas are freed after writing.
  fn generate_output(&mut self, expr: &Expr, inline: bool, dest: OutputDest) {
    let saved_spec = self.format_spec;
    self.format_spec = FormatSpecIr::default_spec();
    self.begin_binary_format();
    self.generate_output_inner(expr, inline, dest);
    self.end_binary_format();
    self.format_spec = saved_spec;
  }

  fn generate_output_inner(&mut self, expr: &Expr, inline: bool, dest: OutputDest) {
    // A lexicon renders as its agreed non-JSON shape (`{...}`), never as a raw
    // descriptor value. Detection happens before expression generation so a
    // stored, referenced, or rvalue lexicon all resolve to the same descriptor
    // slot (LDP-0005 §3.7, T-059).
    let output_type_str = self.lookup_expr_type(expr);
    if reference_lexicon_type_parts(&output_type_str)
      .or_else(|| lexicon_type_parts(&output_type_str))
      .is_some()
    {
      let (container, value_ty) = Self::unwrap_or_panic(
        self.generate_lexicon_receiver(expr, None),
        "lexicon output receiver",
      );
      let key_ty = IrType::struct_ref("text");
      let unit = self
        .lookup_expr_unit(expr)
        .map(|u| Self::bare_unit_text(&u))
        .unwrap_or_default();
      let text = self.format_lexicon_value(container, &key_ty, &value_ty, &unit, false);
      let text = self.as_text_value(text);
      self.generate_output_text(text, inline, dest);
      return;
    }

    // `.dimensions` owns a fresh descriptor and payload; render it and release
    // the temporary, because nothing else will.
    if self.is_dimensions_expr(expr) {
      let value = self.generate_expr(expr);
      let dimensions_type = IrType::dynamic_array(IrType::U64, 1);
      let text = self.format_dynamic_array_value(value, &IrType::U64, 1);
      self.builder.destroy(value, dimensions_type);
      self.generate_output_text(text, inline, dest);
      return;
    }

    // A whole dynamic array renders as plain bracketed values (§3.4), the same
    // form string embedding uses. Without this branch the descriptor's `ptr`
    // word would be mistaken for text data and raw element bytes would be
    // written to the stream.
    if let Some(IrType::DynamicArray { element, rank }) = self.dynamic_array_operand_type(expr) {
      // Render from the descriptor's storage: a stored array is read in place, and
      // an rvalue is materialised once into a statement temporary. A member read
      // yields the descriptor *value*, which has no address to walk the payload
      // from, so resolving storage is what keeps field arrays renderable
      // (LDP-0003 §3.4, §2.1.8).
      let descriptor = Self::unwrap_or_panic(
        self.dynamic_array_storage(expr),
        "resolving dynamic-array storage for output",
      )
      .map(|(address, _)| address);
      let descriptor = match descriptor {
        Some(address) => address,
        None => ice!("an array operand has no storage to render"),
      };
      let text = self.format_dynamic_array_value(descriptor, &element, rank);
      self.generate_output_text(text, inline, dest);
      return;
    }

    // A dynamic-array rvalue (a call result, say) has no storage. Materialise
    // its descriptor in a slot, render it, then release the payload — the
    // operand owns it and nothing else will (LDP-0003 §3.1.2). A reference
    // (`ref to x`) points at a borrowed descriptor copy and is not released,
    // and neither is a payload read out of stored storage (`value of` a stored
    // optional): the storage keeps it, so the descriptor is only copied into a
    // slot for rendering. `expr_reads_stored_owning_value` is the same rule a
    // binding uses before it deep-copies.
    let output_type_str = self.lookup_expr_type(expr);
    let effective_output_str = Self::effective_type_spelling(&output_type_str).to_string();
    if is_array_type_str(&effective_output_str) {
      let output_type = self.type_string_to_ir_type(&effective_output_str);
      let array_type = output_type.clone();
      let requested_type = self.type_string_to_ir_type(&output_type_str);
      if let Some((element, rank)) = Self::array_view(&array_type) {
        let value = Self::unwrap_or_panic(
          self.try_generate_expr_with_resolved_type(expr, Some(&requested_type)),
          "outputting an array value",
        );
        // A descriptor *value* has no address to walk the payload from, so it is
        // copied into a slot for rendering. Only a payload this statement owns is
        // released afterwards; a `value of` a stored optional borrows its
        // payload (see the comment above), so its descriptor copy is left
        // alone.
        let needs_slot = !matches!(
          self.get_value_type(value),
          IrType::Ptr(_) | IrType::Reference { .. }
        );
        let owns_payload = needs_slot && !self.expr_reads_stored_owning_value(expr);
        // (A direct reference-to-array operand is its descriptor address: it
        // needs no slot and owns no payload.)
        let slot = if needs_slot {
          let slot = self.builder.alloca(array_type.clone());
          self.builder.store(value, slot);
          slot
        } else {
          value
        };
        let text = self.format_dynamic_array_value(slot, element, rank);
        if owns_payload {
          self.take_statement_temp(value);
          self.emit_dynamic_array_destroy(slot, array_type);
        }
        self.generate_output_text(text, inline, dest);
        return;
      }
    }

    let value = self.generate_expr(expr);
    let raw_value_type = self.get_value_type(value);
    let was_reference = matches!(raw_value_type, IrType::Reference { .. });
    // A reference operand reads through to its target value: scalar references
    // format the loaded target, while a reference-to-array renders its
    // descriptor directly (the reference value *is* the descriptor address).
    let (value, value_type) = match raw_value_type {
      IrType::Reference { target } => match target.as_ref() {
        IrType::DynamicArray { element, rank } => {
          let text = self.format_dynamic_array_value(value, element, *rank);
          self.generate_output_text(text, inline, dest);
          return;
        }
        IrType::Lexicon { key, value: inner } => {
          let text = self.format_lexicon_value(value, key, inner, "", false);
          let text = self.as_text_value(text);
          self.generate_output_text(text, inline, dest);
          return;
        }
        other => {
          let loaded = self.load_reference_target(value, target.as_ref());
          (loaded, other.clone())
        }
      },
      other => (value, other),
    };

    // An optional renders its present payload or the text `nothing`
    // (LDP-0014).
    if matches!(&value_type, IrType::Optional(_)) {
      let text = self.format_value_piece(value, &value_type, "", false, false);
      let text = self.as_text_value(text);
      self.generate_output_text(text, inline, dest);
      return;
    }

    // A binary value prints as uppercase hex (or the summary placeholder),
    // never its internal descriptor or raw bytes (LDP-0014).
    if matches!(&value_type, IrType::Struct { name } if name == "binary") {
      let label = self.call_format_binary_value(value);
      let label = self.as_text_value(label);
      self.generate_output_text(label, inline, dest);
      return;
    }

    // Composite and enum values render with the shared formatter instead of
    // falling through to the scalar text path.
    match &value_type {
      IrType::Struct { name }
        if name != "text"
          && name != "binary"
          && self.type_layouts.contains_key(name)
          && !self.enum_types.contains(name) =>
      {
        let json = self.generate_struct_json(value, name, false);
        let json = self.as_text_value(json);
        self.generate_output_text(json, inline, dest);
        return;
      }
      IrType::Struct { name } if self.enum_types.contains(name) => {
        let enum_type = value_type.clone();
        let enum_alloc = self.builder.alloca(enum_type);
        self.builder.store(value, enum_alloc);
        let dispatch_name = format!("__lale_enum_fmt_{}", name);
        let formatted = self.enum_format_call(&dispatch_name, enum_alloc);
        self.generate_output_text(formatted, inline, dest);
        return;
      }
      _ => {}
    }

    // Extract ptr and bytes from the text value. For in-register structs
    // (e.g. const_string, build_text_value, fn return values), use
    // extract_field to avoid a 64-byte alloca. For pointer-to-text,
    // use get_field_ptr + load.
    let (ptr, byte_len) = match &value_type {
      IrType::Ptr(_) => {
        let ptr_field = self.builder.get_field_ptr(value, "text", 0);
        let p = self.builder.load(ptr_field, IrType::raw_ptr());
        let len_field = self.builder.get_field_ptr(value, "text", 1);
        let l = self.builder.load(len_field, IrType::U64);
        (p, l)
      }
      IrType::Struct { name } if name == "text" => {
        let p = self
          .builder
          .extract_field(value, "text", 0, IrType::raw_ptr());
        let l = self.builder.extract_field(value, "text", 1, IrType::U64);
        (p, l)
      }

      IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64 => {
        let text_val = self.call_format_int(value, &value_type);
        let p = self
          .builder
          .extract_field(text_val, "text", 0, IrType::raw_ptr());
        let l = self.builder.extract_field(text_val, "text", 1, IrType::U64);
        (p, l)
      }
      IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 => {
        let text_val = self.call_format_int(value, &value_type);
        let p = self
          .builder
          .extract_field(text_val, "text", 0, IrType::raw_ptr());
        let l = self.builder.extract_field(text_val, "text", 1, IrType::U64);
        (p, l)
      }
      IrType::F16 | IrType::F32 | IrType::F64 => {
        let text_val = self.call_format_float(value, &value_type);
        let p = self
          .builder
          .extract_field(text_val, "text", 0, IrType::raw_ptr());
        let l = self.builder.extract_field(text_val, "text", 1, IrType::U64);
        (p, l)
      }
      IrType::Bool => {
        let text_val = self.call_format_bool(value);
        let p = self
          .builder
          .extract_field(text_val, "text", 0, IrType::raw_ptr());
        let l = self.builder.extract_field(text_val, "text", 1, IrType::U64);
        (p, l)
      }
      IrType::Char => {
        let text_val = self.call_format_char(value, &value_type);
        let p = self
          .builder
          .extract_field(text_val, "text", 0, IrType::raw_ptr());
        let l = self.builder.extract_field(text_val, "text", 1, IrType::U64);
        (p, l)
      }
      IrType::Byte => {
        let text_val = self.call_format_byte(value);
        let p = self
          .builder
          .extract_field(text_val, "text", 0, IrType::raw_ptr());
        let l = self.builder.extract_field(text_val, "text", 1, IrType::U64);
        (p, l)
      }
      _ => {
        ice!(
          "generate_output: unsupported value type for output (expected text, numeric, bool, char, or byte)"
        );
      }
    };

    let fd = match dest {
      OutputDest::Stdout => self.builder.const_int(IrType::I32, 1),
      OutputDest::Stderr => self.builder.const_int(IrType::I32, 2),
    };

    if inline {
      let _ = self
        .builder
        .call_named("write", vec![fd, ptr, byte_len], IrType::I64);
    } else {
      let nl_buf = self.builder.alloca(IrType::U8);
      let newline_val = self.builder.const_int(IrType::U8, 10);
      self.builder.store(newline_val, nl_buf);

      let _ = self
        .builder
        .call_named("write", vec![fd, ptr, byte_len], IrType::I64);
      let one = self.builder.const_int(IrType::I64, 1);
      let _ = self
        .builder
        .call_named("write", vec![fd, nl_buf, one], IrType::I64);
    }

    // Free the string data after writing, but ONLY if the expression
    // produced freshly-allocated data (embedding, concat, fn_call,
    // type-to-str conversion). A text-typed variable reference is owned by
    // the variable and freed at scope exit — freeing it here would be a
    // double-free. A NON-str variable reference still passes through a
    // type-to-str conversion that allocates fresh data, so those must be
    // freed here too (this was the source of the noisy heap leak when
    // writing an integer/float/bool/char variable).
    let needs_free = match &value_type {
      // Type-to-str conversions always produce freshly-allocated data.
      IrType::I8
      | IrType::I16
      | IrType::I32
      | IrType::I64
      | IrType::U8
      | IrType::U16
      | IrType::U32
      | IrType::U64
      | IrType::F16
      | IrType::F32
      | IrType::F64
      | IrType::Bool
      | IrType::Char
      | IrType::Byte => true,
      // text-typed values: a plain variable reference is owned elsewhere, and
      // so is a field read from stored storage or an element read from a
      // dynamic array — the owner releases it (LDP-0003 §3.1.1). A reference
      // is never freed: its bytes belong to the origin (LDP-0003 §3.1.4).
      // An owned snapshot (`value at r` on a count-carrying reference) or a
      // freshly copied temporary has neither property and is released here.
      IrType::Reference { .. } => false,
      _ => {
        !was_reference
          && !self.expr_reads_stored_owning_value(expr)
          && !self.expr_borrows_dynamic_array_element(expr)
      }
    };
    if needs_free {
      // An internally-copied temporary is this statement's to release; the free
      // below is that release.
      self.take_statement_temp(value);
      self
        .builder
        .call_void_named("__lale_free_pointer", vec![ptr]);
    }
  }

  /// Output a pre-built string (text value) to a destination.
  /// Used by enum/composite debug formatting to bypass expression generation.
  fn generate_output_text(&mut self, text_val: ValueId, inline: bool, dest: OutputDest) {
    // Extract ptr and bytes from the text value. Use extract_field (not
    // get_field_ptr) so an in-register text value doesn't allocate a
    // temporary slot that would leak.
    let ptr = self
      .builder
      .extract_field(text_val, "text", 0, IrType::raw_ptr());
    let byte_len = self.builder.extract_field(text_val, "text", 1, IrType::U64);

    let fd = match dest {
      OutputDest::Stdout => self.builder.const_int(IrType::I32, 1),
      OutputDest::Stderr => self.builder.const_int(IrType::I32, 2),
    };

    if inline {
      let _ = self
        .builder
        .call_named("write", vec![fd, ptr, byte_len], IrType::I64);
    } else {
      let nl_buf = self.builder.alloca(IrType::U8);
      let newline_val = self.builder.const_int(IrType::U8, 10);
      self.builder.store(newline_val, nl_buf);

      let _ = self
        .builder
        .call_named("write", vec![fd, ptr, byte_len], IrType::I64);
      let one = self.builder.const_int(IrType::I64, 1);
      let _ = self
        .builder
        .call_named("write", vec![fd, nl_buf, one], IrType::I64);
    }

    // Pre-built strings from generate_output_text are always owned (concat results).
    self
      .builder
      .call_void_named("__lale_free_pointer", vec![ptr]);
  }

  /// Generate code for a stdin read statement.
  /// The target variable is allocated and initialized by a synthetic VarDefStmt
  /// injected by the AST builder.
  fn generate_stdin(&mut self, stdin: &StdinStmt) -> CompileResult<()> {
    let var_name = stdin.target.node.join(".");

    let var_info = self
      .lookup_var(&var_name)
      .ok_or_else(|| IrGenError::InvalidBuilderState {
        reason: format!(
          "read target '{}' not found in scope. Synthetic VarDefStmt should have registered it.",
          var_name
        ),
      })?;

    let var_type = var_info.var_type.clone();

    // `read` always produces a str — verify the target is str
    if !matches!(&var_type, IrType::Struct { name } if name == "text") {
      return Err(
        IrGenError::InvalidBuilderState {
          reason: format!(
            "read requires a str variable, but '{}' has type {:?}",
            var_name, var_type
          ),
        }
        .into(),
      );
    }

    // Call __lale_read_line() -> str
    let result = self
      .builder
      .call_named("__lale_read_line", vec![], IrType::struct_ref("text"));

    // Store the result in the target variable
    let ptr = self.var_ptr(&var_info);
    self.builder.store(result, ptr);

    Ok(())
  }

  /// Generate code for an add error statement: `add error expr`.
  fn generate_add_error(&mut self, add_error: &AddErrorStmt) {
    let value = self.generate_expr(&add_error.value);
    self.builder.push_error(value);
  }

  /// Generate code to drain the error stack with the `Alert` level token and a
  /// runtime UTC timestamp, matching the format of a plain `alert` line.
  fn generate_drain_errors_alert(&mut self) {
    let level = format!("{}Alert{}\t", self.a_red(), self.a_reset());
    self.builder.drain_errors(true, Some(level), true);
  }

  /// Generate code for an alert output statement: `alert expr` → stderr with an `Alert` level token.
  fn generate_alert(&mut self, alert: &AlertStmt) {
    let red = self.a_red();
    self.generate_leveled_output("Alert", 1, red, &alert.value, &alert.location, false);
  }

  /// Generate code for an expression without a resolved type.
  /// Thin panic-wrapper around `try_generate_expr`.
  /// Returns the IR ValueId representing the result.
  fn generate_expr(&mut self, expr: &Expr) -> ValueId {
    Self::unwrap_or_panic(self.try_generate_expr(expr), "generate_expr")
  }

  /// Generate code for an expression without a resolved type, returning Result on failure.
  fn try_generate_expr(&mut self, expr: &Expr) -> CompileResult<ValueId> {
    self.try_generate_expr_with_resolved_type(expr, None)
  }

  /// Generate code for an expression, optionally guided by a type hint.
  /// Thin panic-wrapper around `try_generate_expr_with_resolved_type`.
  /// See that function for the meaning of `type_hint`.
  fn generate_expr_with_resolved_type(
    &mut self,
    expr: &Expr,
    type_hint: Option<&IrType>,
  ) -> ValueId {
    Self::unwrap_or_panic(
      self.try_generate_expr_with_resolved_type(expr, type_hint),
      "generate_expr_with_resolved_type",
    )
  }

  /// Generate code for an expression, optionally guided by a type hint.
  ///
  /// `type_hint` is only needed for bare numeric literals (IntLiteral, UintLiteral,
  /// FloatLiteral) which have no self-evident bit width. It must be `Some` for these —
  /// passing `None` for a bare literal causes `ice!()`. For all other expressions
  /// (identifiers, function calls, member access, binary ops, etc.), the type is
  /// determined by what the expression *is*, not by context, and `type_hint` is unused.
  fn try_generate_expr_with_resolved_type(
    &mut self,
    expr: &Expr,
    type_hint: Option<&IrType>,
  ) -> CompileResult<ValueId> {
    Ok(match expr {
      Expr::Binary(binary) => {
        // `optional == nothing` / `!=` tests presence. Lower it before the
        // array rules see an optional array operand (LDP-0003 §3.1.2).
        if let Some(value) = self.try_generate_optional_nothing_comparison(binary)? {
          return Ok(value);
        }
        // Lexicon content equality (LDP-0005 §3.8): operands are descriptor
        // slots and the comparison is deep, keyed by byte-exact keys, with
        // equal keys requiring equal values.
        if matches!(binary.operator, BinaryOp::Eq | BinaryOp::NotEq) {
          let left_type = self.lookup_expr_type(&binary.left);
          let right_type = self.lookup_expr_type(&binary.right);
          if is_lexicon_type_str_through_reference(&left_type)
            || is_lexicon_type_str_through_reference(&right_type)
          {
            return self.try_generate_lexicon_equality(binary);
          }
        }
        // An array operand selects the array rules of LDP-0003 §3.7. The
        // operands are resolved through their *storage*, so an array value is
        // never handed to the scalar binary path (where a descriptor would be
        // read as a number).
        if self.is_array_binary_expression(binary, type_hint) {
          return self.try_generate_array_binary(binary, type_hint);
        }
        // For binary operations, the left operand usually determines the type hint
        // for the right operand (e.g., `j > 2` where j is i32 → 2 should be i32).
        // But when the left operand is an untyped numeric literal and no type hint
        // is available, the operand type comes from the right operand (e.g.
        // `4 ⋅ π` → `4` infers f64 from `π`). This mirrors the semantic analyzer's
        // context-aware literal inference.
        let left_is_untyped_literal = matches!(
          &*binary.left,
          Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::FloatLiteral(_) | Expr::HexLiteral(_)
        );
        let right_is_untyped_literal = matches!(
          &*binary.right,
          Expr::IntLiteral(_) | Expr::UintLiteral(_) | Expr::FloatLiteral(_) | Expr::HexLiteral(_)
        );

        if type_hint.is_none() && left_is_untyped_literal && !right_is_untyped_literal {
          let right = self.try_generate_expr_with_resolved_type(&binary.right, None)?;
          let right_type = self.get_value_type(right);
          let left = self.try_generate_expr_with_resolved_type(&binary.left, Some(&right_type))?;
          self.generate_binary_op(left, right, &binary.operator, &binary.location)
        } else {
          let left = self.try_generate_expr_with_resolved_type(&binary.left, type_hint)?;
          let left_type = self.get_value_type(left);
          let right = self.try_generate_expr_with_resolved_type(&binary.right, Some(&left_type))?;
          self.generate_binary_op(left, right, &binary.operator, &binary.location)
        }
      }

      Expr::Unary(unary) => self.generate_unary_expr(unary, type_hint),

      Expr::Conversion(conv) => {
        if TypeInference::type_name_to_string(&conv.target_type) == "text" {
          return self.try_generate_text_conversion(conv);
        }
        // Convert the target type first so we can pass it as context to the
        // inner expression. This ensures that `10 as u64` generates `const u64`
        // instead of `const i64`, avoiding mixed-type arithmetic bugs.
        let target_ir_type = self.type_name_to_ir_type(&conv.target_type);
        // A conversion to `T?` wraps the value with `some`, so the operand has
        // type `T`. Passing `T?` down would make a literal emit `const i32? 5`,
        // which no store or materialiser can place (LDP-0003 §2.1.2).
        let operand_ir_type = match &target_ir_type {
          IrType::Optional(inner) => inner.as_ref().clone(),
          IrType::Char => IrType::U32,
          other => other.clone(),
        };
        let src_value =
          self.try_generate_expr_with_resolved_type(&conv.operand, Some(&operand_ir_type))?;
        let source_ir_type = self.get_value_type(src_value);
        self.generate_type_conversion(src_value, source_ir_type, target_ir_type)
      }
      Expr::Identifier(ident) if ident.is_pi() => {
        // `π` is a reserved built-in constant, folded to a float literal. Use
        // the surrounding type hint when it is a float, otherwise `f64`.
        let ir_type = match type_hint.cloned() {
          Some(t) if matches!(t, IrType::F16 | IrType::F32 | IrType::F64) => t,
          _ => IrType::F64,
        };
        self
          .builder
          .const_float(ir_type, crate::ast::PI_CONSTANT_VALUE)
      }
      Expr::Identifier(ident) => {
        // Look up the variable in our scope stack.
        // For multi-segment paths, if the first segment is an enum type,
        // use only the last segment as the variable/function name.
        let var_name = if ident.path.len() > 1 && self.enum_types.contains(&ident.path[0]) {
          ident.path.last().cloned().unwrap_or_default()
        } else {
          ident.path.join(".")
        };
        if let Some(var_info) = self.lookup_var(&var_name) {
          // Constant propagation: fold a module-global that is effectively
          // constant (never reassigned, never shared) to an IR constant instead
          // of a load. Function-locals (global_id == None) and suite-scoped
          // variables (which shadow module globals and are invisible to the
          // symbol manager's global-scope lookup) are deliberately skipped.
          if self.suite_scope_name.is_none()
            && var_info.global_id.is_some()
            && let Some(cv) = self.lookup_effectively_constant(&var_name)
            && let Some(value) = self.emit_const_value(&var_info.var_type, &cv)
          {
            return Ok(value);
          }
          // Get the pointer to the variable (GlobalAddr for globals, alloca for locals)
          let ptr = self.var_ptr(&var_info);
          // Arrays (fixed and dynamic) and lexicons are pointer-like in the IR:
          // the pointer is the storage — a fixed array's elements, a dynamic
          // array's or lexicon's descriptor (LDP-0005 §2.2.1) — so hand it out
          // instead of loading a value. A reference is the opposite: its value
          // is the 8-byte pointer stored in the slot (LDP-0003 §3.1.4), so load
          // it.
          if matches!(
            var_info.var_type,
            IrType::Array { .. } | IrType::DynamicArray { .. }
          ) {
            ptr
          } else {
            // A lexicon read is a value: load the 56-byte descriptor words.
            // Mutations take the storage address through `var_ptr` directly.
            self.builder.load(ptr, var_info.var_type)
          }
        } else if self.is_zero_arg_function(&var_name) {
          // Zero-argument function call (e.g., enum variant constructor "Red")
          self.call_zero_arg_function(&var_name)
        } else if let Some((gid, ir_ty)) = self.lookup_imported_global(&var_name) {
          // Imported global: reference the shared storage by name.
          let ptr = self.builder.global_addr(gid);
          if matches!(ir_ty, IrType::Array { .. } | IrType::DynamicArray { .. }) {
            ptr
          } else {
            self.builder.load(ptr, ir_ty)
          }
        } else {
          return Err(IrGenError::UndefinedVariable { name: var_name }.into());
        }
      }
      Expr::IntLiteral(int_lit) => self.generate_int_literal(int_lit, type_hint),
      Expr::UintLiteral(uint_lit) => self.generate_uint_literal(uint_lit, type_hint),
      Expr::FloatLiteral(float_lit) => self.generate_float_literal(float_lit, type_hint),
      Expr::HexLiteral(hex_lit) => self.generate_hex_literal(hex_lit, type_hint),
      Expr::BinaryLiteral(bin_lit) => self.generate_binary_literal(bin_lit, type_hint),
      Expr::CharLiteral(char_lit) => self.generate_char_literal(char_lit),
      Expr::BoolLiteral(bool_lit) => self.generate_bool_literal(bool_lit),
      Expr::StringLiteral(str_lit) => self.generate_string_literal(str_lit),
      Expr::ArrayLiteral(arr_lit) => {
        // In a dynamic-array context the literal builds a descriptor plus an
        // owned payload, exactly as a `var ... as array of T = [...]`
        // declaration does (LDP-0003 §2.1.8). An optional array context builds
        // the inner descriptor and wraps it. The result is an owned statement
        // temporary unless the consumer moves it.
        let array_hint = match type_hint {
          Some(hint @ IrType::DynamicArray { .. }) => Some((hint.clone(), false)),
          Some(IrType::Optional(inner))
            if matches!(inner.as_ref(), IrType::DynamicArray { .. }) =>
          {
            Some(((**inner).clone(), true))
          }
          _ => None,
        };
        if let Some((array_type, wrap_optional)) = array_hint {
          let (element, rank) = match &array_type {
            IrType::DynamicArray { element, rank } => ((**element).clone(), *rank),
            other => ice!("dynamic-array literal hint expected, got '{other}'"),
          };
          let slot = self.builder.alloca(array_type.clone());
          // An array literal evaluated inside an enclosing partial copy must
          // carry that copy's cleanup frames: if this literal's payload cannot
          // be allocated, the enclosing payload is not yet complete either.
          let frames = self.copy_frames.clone();
          self
            .initialize_dynamic_array_from_literal(slot, &element, rank, arr_lit, &frames, None)?;
          let descriptor = self.builder.load(slot, array_type.clone());
          if wrap_optional {
            let optional_type = IrType::optional(array_type);
            let wrapped = self.builder.some(descriptor);
            self.register_owned_temp_as(wrapped, optional_type);
            return Ok(wrapped);
          }
          self.register_owned_temp_as(descriptor, array_type);
          return Ok(descriptor);
        }
        // Generate fixed-array literal initialization
        self.generate_array_literal(arr_lit, type_hint)
      }
      Expr::LexiconLiteral(lit) => {
        // A literal is built in a temporary slot and yields its descriptor
        // value, registered as an owned statement temporary unless a consumer
        // moves it (mirroring a dynamic-array literal, LDP-0005 §2.1).
        let lex_type = match type_hint {
          Some(hint @ IrType::Lexicon { .. }) => hint.clone(),
          _ => match lit.entries.first() {
            Some(first) => {
              let value_type_str = self.lookup_expr_type(&first.value);
              let value_ty = self.type_string_to_ir_type(&value_type_str);
              IrType::text_lexicon(value_ty)
            }
            None => {
              return Err(CompileError::Generic(
                "an empty lexicon literal requires a declared lexicon type (LDP-0005 §3.3)"
                  .to_string(),
              ));
            }
          },
        };
        let IrType::Lexicon { value, .. } = &lex_type else {
          ice!("lexicon literal type checked above");
        };
        let value_ty = (**value).clone();
        let slot = self.builder.alloca(lex_type.clone());
        self.initialize_lexicon_literal(slot, &value_ty, lit)?;
        let descriptor = self.builder.load(slot, lex_type.clone());
        self.register_owned_temp_as(descriptor, lex_type);
        descriptor
      }
      Expr::KeyIn(key_in) => {
        // Receiver-first evaluation order (LDP-0005 §2.2.1): the lexicon
        // receiver is evaluated before the key. A stored receiver is
        // snapshotted before a key expression that may call a function.
        let fallback_value_ty = match type_hint {
          Some(IrType::Optional(inner)) => Some(inner.as_ref()),
          _ => None,
        };
        let (container, value_ty, snapshot) =
          self.generate_lexicon_read_receiver(&key_in.container, &key_in.key, fallback_value_ty)?;
        let key = self
          .try_generate_expr_with_resolved_type(&key_in.key, Some(&IrType::struct_ref("text")))?;
        self.register_lexicon_text_temporary(&key_in.key, key, &IrType::struct_ref("text"));
        let result = self.builder.lexicon_get(container, key, value_ty.clone());
        if let Some(snapshot) = snapshot {
          self.builder.cleanup_release(snapshot.copy);
          self
            .builder
            .destroy(snapshot.slot, IrType::text_lexicon(value_ty));
        }
        result
      }
      Expr::Exists(inner) => {
        let target = Self::ungrouped_expr(inner);
        let Expr::KeyIn(key_in) = target else {
          return Err(CompileError::Generic(
            "'exists' requires a lexicon key lookup (LDP-0005 §2)".to_string(),
          ));
        };
        // Receiver-first, then the key; membership does not copy the value.
        let (container, value_ty, snapshot) =
          self.generate_lexicon_read_receiver(&key_in.container, &key_in.key, None)?;
        let key = self
          .try_generate_expr_with_resolved_type(&key_in.key, Some(&IrType::struct_ref("text")))?;
        self.register_lexicon_text_temporary(&key_in.key, key, &IrType::struct_ref("text"));
        let result = self
          .builder
          .lexicon_exists(container, key, value_ty.clone());
        if let Some(snapshot) = snapshot {
          self.builder.cleanup_release(snapshot.copy);
          self
            .builder
            .destroy(snapshot.slot, IrType::text_lexicon(value_ty));
        }
        result
      }
      Expr::FnCallExpr(fn_call) => {
        let value = self.generate_fn_call_expr(fn_call, type_hint);
        // A call result that owns heap data is a temporary of the enclosing
        // statement unless a consumer moves it into storage (LDP-0003 §3.1.2).
        self.register_owned_temp(value);
        value
      }
      Expr::IndirectCall(call) => {
        let value = self.generate_indirect_call_expr(call, type_hint);
        self.register_owned_temp(value);
        value
      }
      Expr::MemberAccess(member_access) => {
        // Enum-variant access: `Shape.Point` where `Shape` is an enum type.
        if let Expr::Identifier(id) = &*member_access.object {
          let enum_name = id.name().to_string();
          if self.enum_types.contains(&enum_name) {
            if self.is_zero_arg_function(&member_access.member.node) {
              return Ok(self.call_zero_arg_function(&member_access.member.node));
            }
            return Err(
              IrGenError::UndefinedVariable {
                name: member_access.member.node.clone(),
              }
              .into(),
            );
          }
        }

        // Module-qualified access: `math.e` where `math` is a module name.
        if let Some((gid, ir_ty)) =
          self.module_member_global(&member_access.object, &member_access.member.node)
        {
          let ptr = self.builder.global_addr(gid);
          if matches!(ir_ty, IrType::Array { .. } | IrType::DynamicArray { .. }) {
            return Ok(ptr);
          }
          return Ok(self.builder.load(ptr, ir_ty));
        }

        // Array introspection (LDP-0003 §2.1.3, §4.2.14): `.elements` is the
        // total element count, `.dimensions` an owning rank-1 `array of u64`,
        // `.rank` the statically known rank, `.ptr` the payload address, and
        // (rank 1 only) `.capacity` the spare capacity.
        //
        // `ptr` is also a `text` / `binary` field and an ordinary struct field
        // name, so a non-array object falls through to the normal member path;
        // only the array-exclusive properties report "requires an array".
        if matches!(
          member_access.member.node.as_str(),
          "elements" | "dimensions" | "rank" | "ptr" | "capacity"
        ) {
          let raw_object_type = self.lookup_expr_type(&member_access.object);
          let object_type = Self::effective_type_spelling(&raw_object_type);
          if is_array_type_str(object_type) {
            return match member_access.member.node.as_str() {
              "elements" => self.generate_array_elements(&member_access.object),
              "dimensions" => self.generate_dimensions_array(&member_access.object),
              "rank" => self.generate_array_rank(&member_access.object),
              "ptr" => self.generate_array_ptr(&member_access.object),
              "capacity" => self.generate_array_capacity(&member_access.object),
              _ => unreachable!("array introspection member checked above"),
            };
          }
          // Lexicon introspection (LDP-0005 §2.1.3): `.elements` is the live
          // entry count. `dimensions`, `rank`, `ptr`, and `capacity` are not
          // lexicon members.
          if member_access.member.node == "elements" && is_lexicon_type_str(object_type) {
            let (container, _value_ty) =
              self.generate_lexicon_receiver(&member_access.object, None)?;
            return Ok(self.builder.lexicon_elements(container));
          }
        }

        // Generate code for the object expression
        let member_name = &member_access.member.node;

        // An `inline` array field reads as a **reference** over its own bytes
        // (LDP-0003 §3.2.2): synthesise the view descriptor. Element indexing,
        // `.elements`, `write`, `size of`, `copy of`, and passing it to a `ref`
        // parameter all consume that reference.
        let raw_object_type = self.lookup_expr_type(&member_access.object);
        let object_type = Self::effective_type_spelling(&raw_object_type).to_string();
        if let Some(field_ir) = self.inline_field_ir_type(&object_type, member_name) {
          let (slot, descriptor_type) =
            self.inline_field_descriptor_slot(&member_access.object, member_name, &field_ir)?;
          return Ok(
            self
              .builder
              .bitcast(slot, IrType::reference(descriptor_type)),
          );
        }

        // Resolve the field from the object's **own** (reference-unwrapped)
        // type layout. A blind name scan across every layout can pick an
        // unrelated struct that shares the field name (LDP-0003 §2.1.8).
        if object_type.is_empty() || object_type == "unknown" {
          return Err(CompileError::Generic(format!(
            "cannot resolve member '{member_name}' of expression with unknown type"
          )));
        }
        let effective_ir_type = self.type_string_to_ir_type(&object_type);
        let (field_index, field_type, type_name) =
          self.struct_field_layout(&effective_ir_type, member_name)?;

        let object_val = self.try_generate_expr(&member_access.object)?;
        let object_val_type = self.get_value_type(object_val);

        // A reference to a struct reads its members through the pointer: load
        // the target struct (`text` / `binary` descriptors and user structs
        // alike), then extract the named field (LDP-0003 §3.1.4).
        let object_value = match &object_val_type {
          IrType::Reference { target } => match target.as_ref() {
            IrType::Struct { .. } => self.load_reference_target(object_val, target.as_ref()),
            other => {
              return Err(CompileError::Generic(format!(
                "cannot read member '{member_name}' through a reference to '{other}'"
              )));
            }
          },
          _ => object_val,
        };

        // The constructor returns a pointer to the struct
        // Use ExtractField instruction which handles both struct values and pointers
        let field =
          self
            .builder
            .extract_field(object_value, &type_name, field_index, field_type.clone());
        // A field read from an rvalue borrows storage that dies at the end of
        // the statement; handing out an isolated value keeps an escaping read
        // valid (LDP-0003 §3.1.2). The copy is itself a temporary of this
        // statement.
        if self.is_statement_temp(object_val) && self.type_owns_heap_data(&field_type) {
          let copied = if matches!(field_type, IrType::DynamicArray { .. }) {
            self.emit_dynamic_array_deep_copy(field, &field_type)
          } else {
            self.builder.deep_copy(field, field_type.clone())
          };
          self.register_owned_temp_as(copied, field_type.clone());
          return Ok(copied);
        }
        field
      }
      Expr::ArrayIndex(arr_idx) => {
        // Check if there are any indices
        if arr_idx.indices.is_empty() {
          return self.try_generate_expr(&arr_idx.array); // Return array itself if no index
        }

        // A dynamic array reads its element through the descriptor's `ptr` and
        // per-dimension `count_i` fields instead of compile-time extents. The
        // walk recurses through a jagged element type, and a partial index yields
        // the stored inner descriptor's address (LDP-0003 §2.1.7).
        if let Some((descriptor, array_type)) =
          self.dynamic_array_operand_storage(&arr_idx.array)?
        {
          // An rvalue operand (a call result) dies at the end of the statement,
          // so a read of an owning element would dangle past it: the read takes
          // an independent value (LDP-0003 §3.1.2).
          let operand_is_temporary = !self.is_dynamic_array_lvalue(&arr_idx.array);
          let (address, value_type) = self.dynamic_array_index_walk(
            descriptor,
            &array_type,
            &arr_idx.indices,
            &arr_idx.location,
          )?;
          if matches!(value_type, IrType::DynamicArray { .. }) {
            if !operand_is_temporary {
              return Ok(address);
            }
            // The outer temporary dies at the end of the statement, so an inner
            // descriptor read out of it is copied (deeply) into a slot the
            // statement's release handles.
            let copied = self.emit_dynamic_array_deep_copy(address, &value_type);
            let slot = self.builder.alloca(value_type.clone());
            self.builder.store(copied, slot);
            self.register_owned_temp_as(slot, value_type.clone());
            return Ok(slot);
          }
          let loaded = self.builder.load(address, value_type.clone());
          if operand_is_temporary && self.type_owns_heap_data(&value_type) {
            let copied = self.emit_owned_value_copy(loaded, &value_type);
            // This is an internal copy of an element, not a `text`/`binary`
            // call result, so register it explicitly: `register_owned_temp`
            // skips text/binary values whose consumer already releases them.
            self.register_owned_temp_as(copied, value_type.clone());
            return Ok(copied);
          }
          return Ok(loaded);
        }

        // Generate code for the array expression. A fixed array (an `inline`
        // struct field) reaches here either as an **address** (`ptr<[N x T]>`,
        // from stored storage) or as an **in-register value** (`[N x T]`, read
        // out of an rvalue struct). Both share one index computation; they
        // differ only in how the element is fetched (LDP-0003 §3.2.1).
        let array_val = self.try_generate_expr(&arr_idx.array)?;
        let operand_ty = self.get_value_type(array_val);
        let array_ty = match &operand_ty {
          IrType::Array { .. } => operand_ty.clone(),
          IrType::Ptr(inner) if matches!(inner.as_ref(), IrType::Array { .. }) => {
            inner.as_ref().clone()
          }
          other => {
            return Err(CompileError::Generic(format!(
              "indexing requires an array, but the operand has type '{other}'"
            )));
          }
        };

        let (linear_index, element_type) =
          self.fixed_array_linear_index(&array_ty, &arr_idx.indices, &arr_idx.location)?;

        // An in-register value has no address: extract the element from it.
        if matches!(operand_ty, IrType::Array { .. }) {
          return Ok(
            self
              .builder
              .extract_array_element(array_val, linear_index, element_type),
          );
        }

        // Lale uses 1-based indexing like Julia/MATLAB/Fortran; memory access is
        // 0-based, which the linear index has already accounted for. The array
        // value is its storage's address, so the element is address + index×size.
        let element_size = self.ir_type_size(&element_type);
        let size_const = self.builder.const_int(IrType::I64, element_size);
        let offset = self.builder.mul(linear_index, size_const, IrType::I64);
        let addr = self.builder.add(array_val, offset, IrType::raw_ptr());

        // Load from computed address
        self.builder.load(addr, element_type)
      }
      Expr::CompilerConst(cc) => {
        match cc.kind {
          CompilerConstKind::Function => {
            // Semantic analysis should have rejected #function_name at global scope.
            let fn_name = self.current_function.clone().unwrap_or_else(|| {
              ice!("CompilerConst::Function used outside any function — semantic analysis should have rejected this");
            });
            self.builder.const_string(&fn_name)
          }
          CompilerConstKind::SourceLine => {
            self.builder.const_int(IrType::I32, cc.location.line as i64)
          }
          CompilerConstKind::SourceFile => self.builder.const_string(&cc.location.source_file),
          CompilerConstKind::Main => {
            // For now, always return false (0)
            self.builder.const_bool(false)
          }
          CompilerConstKind::CompileTime => {
            // Generate compilation timestamp (using build-time environment variable)
            // For runtime compile time, use the line number as a placeholder
            let timestamp = format!("line {}", cc.location.line);
            self.builder.const_string(&timestamp)
          }
          CompilerConstKind::CompilerVersion => {
            // Generate compiler version string
            self.builder.const_string(env!("CARGO_PKG_VERSION"))
          }
          CompilerConstKind::Posix => self.builder.const_bool(cfg!(unix)),
          CompilerConstKind::Linux => self
            .builder
            .const_bool(cfg!(any(target_os = "linux", target_os = "android"))),
          CompilerConstKind::Darwin => self.builder.const_bool(cfg!(target_vendor = "apple")),
          CompilerConstKind::Wasi => self.builder.const_bool(cfg!(target_os = "wasi")),
          CompilerConstKind::Windows => self.builder.const_bool(cfg!(target_family = "windows")),
          CompilerConstKind::Debug => self.builder.const_bool(self.is_debug),
          CompilerConstKind::Mode => {
            let mode = if self.test_mode { "test" } else { "run" };
            self.builder.const_string(mode)
          }
        }
      }
      Expr::Allocate(allocate) => self.generate_allocate(allocate),
      Expr::Grouped(expr) => self.try_generate_expr_with_resolved_type(expr, type_hint)?,
      Expr::NothingExpr => {
        // nothing in expression context: absent optional
        let inner_type = type_hint
          .and_then(|t| match t {
            IrType::Optional(inner) => Some(inner.as_ref().clone()),
            _ => None,
          })
          .or_else(|| {
            // Fallback: infer from current function's return type (e.g., `return nothing` in T? fn)
            self.current_return_type.as_ref().and_then(|t| match t {
              IrType::Optional(inner) => Some(inner.as_ref().clone()),
              _ => None,
            })
          })
          .unwrap_or_else(|| {
            ice!(
              "'nothing' used without optional type context and current function doesn't return T?"
            )
          });
        self.build_optional_none(&inner_type)
      }
      Expr::HasValue(inner) => {
        // has value: extract is_present tag, compare with true
        let val = self.try_generate_expr(inner)?;
        let inner_type = self.get_value_type(val);
        let real_inner = match &inner_type {
          IrType::Optional(ty) => ty.as_ref().clone(),
          _ => return Ok(self.builder.const_bool(true)),
        };
        let tag = self.extract_optional_tag(val, &real_inner);
        let false_val = self.builder.const_bool(false);
        self.builder.ne(tag, false_val)
      }
      Expr::HasNoValue(inner) => {
        let val = self.try_generate_expr(inner)?;
        let inner_type = self.get_value_type(val);
        let real_inner = match &inner_type {
          IrType::Optional(ty) => ty.as_ref().clone(),
          _ => return Ok(self.builder.const_bool(false)),
        };
        let tag = self.extract_optional_tag(val, &real_inner);
        let false_val = self.builder.const_bool(false);
        self.builder.eq(tag, false_val)
      }
      Expr::HasErrors => {
        let count = self.builder.error_count();
        let zero = self.builder.const_int(IrType::I64, 0);
        self.builder.ne(count, zero)
      }
      Expr::LastError => self.builder.pop_error(),
      Expr::TryPropagate(inner) => {
        // expr? — if absent, propagate nothing up (return nothing / exit)
        let val = self.try_generate_expr(inner)?;
        let opt_type = self.get_value_type(val);
        if let IrType::Optional(inner_ty) = &opt_type {
          let struct_name = crate::ir::optional_struct_name(inner_ty);
          self.ensure_optional_struct(inner_ty);
          // Extract is_present tag
          let tag_val = self
            .builder
            .extract_field(val, &struct_name, 0, IrType::Bool);
          let false_val = self.builder.const_bool(false);
          let is_absent = self.builder.eq(tag_val, false_val);

          // Create blocks for propagation
          let propagate_block = self.builder.create_block("try.propagate");
          let continue_block = self.builder.create_block("try.continue");
          let merge_block = self.builder.create_block("try.merge");

          self
            .builder
            .cond_br(is_absent, propagate_block, continue_block);

          // Propagate block: handle the absent case
          self.builder.position_at(propagate_block);
          if self.in_user_function {
            // Inside a user function: return nothing
            if let Some(ret_ty) = &self.current_return_type
              && *ret_ty == IrType::Void
            {
              self.builder.ret_void();
            } else {
              // Build a none optional value and return it
              let none = self.build_optional_none(inner_ty);
              self.builder.ret(none);
            }
          } else {
            // Top level: print error and exit
            let func_name = if let Expr::FnCallExpr(fc) = inner.as_ref() {
              fc.target.node.join(".")
            } else if let Expr::Identifier(id) = inner.as_ref() {
              id.name().to_string()
            } else {
              "<expression>".to_string()
            };
            let release_msg = format!("error: function '{}' returned nothing\n", func_name);
            let debug_msg = format!("propagated nothing from '{}'", func_name);
            if self.is_debug {
              let msg_str = self.builder.const_string(&debug_msg);
              let ptr = self.builder.text_get_ptr(msg_str);
              let msg_len = self.builder.text_get_bytes(msg_str);
              let fd = self.builder.const_int(IrType::I32, 2);
              let _ = self
                .builder
                .call_named("write", vec![fd, ptr, msg_len], IrType::I64);
            } else {
              let msg_str = self.builder.const_string(&release_msg);
              let ptr = self.builder.text_get_ptr(msg_str);
              let msg_len = self.builder.text_get_bytes(msg_str);
              let fd = self.builder.const_int(IrType::I32, 2);
              let _ = self
                .builder
                .call_named("write", vec![fd, ptr, msg_len], IrType::I64);
            }
            let code = self.builder.const_int(IrType::I32, 1);
            self.builder.call_void_named("__lale_exit", vec![code]);
          }

          // Continue block: unwrap the value
          self.builder.position_at(continue_block);
          let unwrapped =
            self
              .builder
              .extract_field(val, &struct_name, 1, inner_ty.as_ref().clone());
          self.builder.br(merge_block);

          self.builder.position_at(merge_block);
          unwrapped
        } else {
          // Not optional — pass through (semantic analysis should catch this)
          val
        }
      }
    })
  }

  /// Emit integer addition, choosing checked arithmetic when overflow checking
  /// is enabled and the result type is an integer. Floating-point and pointer
  /// addition always use the plain (wrapping) IR instruction.
  fn emit_int_add(
    &mut self,
    lhs: ValueId,
    rhs: ValueId,
    ty: IrType,
    location: &SourceLocation,
  ) -> ValueId {
    if self.checked_overflow && ty.is_integer() {
      self.builder.checked_add(
        lhs,
        rhs,
        ty,
        location.source_file.as_str(),
        location.line as i64,
        location.col as i64,
      )
    } else {
      self.builder.add(lhs, rhs, ty)
    }
  }

  /// Emit integer subtraction, choosing checked arithmetic when overflow
  /// checking is enabled and the result type is an integer.
  fn emit_int_sub(
    &mut self,
    lhs: ValueId,
    rhs: ValueId,
    ty: IrType,
    location: &SourceLocation,
  ) -> ValueId {
    if self.checked_overflow && ty.is_integer() {
      self.builder.checked_sub(
        lhs,
        rhs,
        ty,
        location.source_file.as_str(),
        location.line as i64,
        location.col as i64,
      )
    } else {
      self.builder.sub(lhs, rhs, ty)
    }
  }

  /// Emit integer multiplication, choosing checked arithmetic when overflow
  /// checking is enabled and the result type is an integer.
  fn emit_int_mul(
    &mut self,
    lhs: ValueId,
    rhs: ValueId,
    ty: IrType,
    location: &SourceLocation,
  ) -> ValueId {
    if self.checked_overflow && ty.is_integer() {
      self.builder.checked_mul(
        lhs,
        rhs,
        ty,
        location.source_file.as_str(),
        location.line as i64,
        location.col as i64,
      )
    } else {
      self.builder.mul(lhs, rhs, ty)
    }
  }

  /// Emit integer negation, choosing checked arithmetic when overflow checking
  /// is enabled and the operand type is an integer.
  fn emit_int_neg(&mut self, src: ValueId, ty: IrType, location: &SourceLocation) -> ValueId {
    if self.checked_overflow && ty.is_integer() {
      self.builder.checked_neg(
        src,
        ty,
        location.source_file.as_str(),
        location.line as i64,
        location.col as i64,
      )
    } else {
      self.builder.neg(src, ty)
    }
  }

  /// Emit exponentiation. An integer base uses integer exponentiation (checked
  /// when overflow checking is enabled); a floating-point base keeps `Pow`.
  fn emit_int_pow(
    &mut self,
    base: ValueId,
    exp: ValueId,
    ty: IrType,
    location: &SourceLocation,
  ) -> ValueId {
    if ty.is_integer() {
      if self.checked_overflow {
        self.builder.checked_pow(
          base,
          exp,
          ty,
          location.source_file.as_str(),
          location.line as i64,
          location.col as i64,
        )
      } else {
        self.builder.pow(base, exp, ty)
      }
    } else {
      self.builder.pow(base, exp, ty)
    }
  }

  /// Generate code for a binary operation.
  fn generate_binary_op(
    &mut self,
    left: ValueId,
    right: ValueId,
    op: &BinaryOp,
    location: &SourceLocation,
  ) -> ValueId {
    // A reference operand is read through: concatenation and comparison consume
    // the target value, not the 8-byte reference (LDP-0003 §3.1.4).
    let left = self.binary_operand_value(left, op);
    let right = self.binary_operand_value(right, op);

    // Get the types of both operands
    let left_type = self.get_value_type(left);
    let right_type = self.get_value_type(right);

    // Special case: pointer - pointer returns i64 (signed difference)
    if matches!(op, BinaryOp::Sub)
      && matches!(left_type, IrType::Ptr(_))
      && matches!(right_type, IrType::Ptr(_))
    {
      return self.builder.ptr_diff(left, right);
    }

    // Use the left operand's type as the result type. A scalar dot product keeps
    // that type too: its result is a number of the same kind.
    let result_type = left_type.clone();

    // Emit zero-check before division or modulo
    if matches!(op, BinaryOp::Div | BinaryOp::Mod) {
      let msg = if matches!(op, BinaryOp::Div) {
        "division by zero"
      } else {
        "modulo by zero"
      };
      self.builder.zero_check(
        right,
        msg,
        location.source_file.as_str(),
        location.line as i64,
        location.col as i64,
      );
    }

    match op {
      BinaryOp::Add => self.emit_int_add(left, right, result_type, location),
      BinaryOp::Sub => self.emit_int_sub(left, right, result_type, location),
      BinaryOp::Mul => self.emit_int_mul(left, right, result_type, location),
      BinaryOp::Div => self.builder.div(left, right, result_type),
      BinaryOp::Mod => self.builder.rem(left, right, result_type),
      BinaryOp::Pow => self.emit_int_pow(left, right, result_type, location),
      BinaryOp::Eq => self.builder.eq(left, right),
      BinaryOp::NotEq => self.builder.ne(left, right),
      BinaryOp::HadamardDiv => {
        unreachable!("`⊘` is array-only; semantic analysis gates scalar operands")
      }
      BinaryOp::Lt => self.builder.lt(left, right),
      BinaryOp::LtEq => self.builder.le(left, right),
      BinaryOp::Gt => self.builder.gt(left, right),
      BinaryOp::GtEq => self.builder.ge(left, right),
      BinaryOp::And => self.builder.and(left, right),
      BinaryOp::Or => self.builder.or(left, right),
      BinaryOp::Xor => self.builder.xor(left, right),
      BinaryOp::BitAnd => self.builder.bit_and(left, right, result_type),
      BinaryOp::BitOr => self.builder.bit_or(left, right, result_type),
      BinaryOp::BitXor => self.builder.bit_xor(left, right, result_type),
      BinaryOp::UnsignedLeftShift => self.builder.shl(left, right, result_type),
      BinaryOp::UnsignedRightShift => self.builder.ushr(left, right, result_type),
      BinaryOp::SignedLeftShift => self.builder.shl(left, right, result_type),
      BinaryOp::SignedRightShift => self.builder.shr(left, right, result_type),
      BinaryOp::Append => {
        // String/Array append: a ~ b
        // Generate a Concat IR instruction handled by the interpreter directly
        // (lines 801-950 in interpreter.rs). Future backends can implement their own
        // optimal concatenation strategy.
        self.builder.concat(left, right)
      }
      BinaryOp::Dot => {
        // Scalar integer dot products are multiplication; route them through the
        // checked/wrapping integer path so they obey the overflow policy. Vector
        // and float dot products keep the dedicated Dot instruction.
        if left_type.is_integer() && right_type.is_integer() {
          self.emit_int_mul(left, right, result_type, location)
        } else {
          self.builder.dot(left, right, result_type)
        }
      }
      BinaryOp::Cross => {
        // A cross product reaches IR generation only through the array path
        // (`emit_array_cross`); on scalars semantic analysis has already
        // rejected it.
        unreachable!("scalar cross product reached IR generation — semantic analysis gates it")
      }
    }
  }

  /// Whether `binary` is one of the array operations of LDP-0003 §3.7 and has at
  /// least one dynamic-array operand.
  ///
  /// The array path resolves its operands through their storage, so it must be
  /// selected before the scalar operands are generated (a descriptor address is
  /// not a number). An array *literal* has no type of its own; it takes the
  /// other operand's array type (or the declaration's, when both are literals).
  fn is_array_binary_expression(&self, binary: &BinaryExpr, type_hint: Option<&IrType>) -> bool {
    if !matches!(
      binary.operator,
      BinaryOp::Add
        | BinaryOp::Sub
        | BinaryOp::Mul
        | BinaryOp::HadamardDiv
        | BinaryOp::Mod
        | BinaryOp::Eq
        | BinaryOp::NotEq
        | BinaryOp::Dot
        | BinaryOp::Cross
    ) {
      return false;
    }
    let left_type = self.lookup_expr_type(&binary.left);
    let right_type = self.lookup_expr_type(&binary.right);
    if TypeInference::dynamic_array_rank(&left_type).is_some()
      || TypeInference::dynamic_array_rank(&right_type).is_some()
    {
      return true;
    }
    // Both operands are literals: only a declared array type can give them one.
    // A dot or cross product yields the element type, so a numeric declaration
    // hint types both literal operands as rank-1 arrays of that element.
    if !(Self::is_array_literal(&binary.left) && Self::is_array_literal(&binary.right)) {
      return false;
    }
    match binary.operator {
      BinaryOp::Dot | BinaryOp::Cross => Self::literal_vector_hint(type_hint).is_some(),
      _ => matches!(type_hint, Some(IrType::DynamicArray { .. })),
    }
  }

  /// The array type a literal dot/cross operand takes: the scalar `type_hint`
  /// (the operation's result type is the element type) as a rank-1 array, or the
  /// hint unchanged when it is already an array.
  fn literal_vector_hint(type_hint: Option<&IrType>) -> Option<IrType> {
    match type_hint? {
      array @ IrType::DynamicArray { .. } => Some(array.clone()),
      scalar if scalar.is_numeric() => Some(IrType::dynamic_array(scalar.clone(), 1)),
      _ => None,
    }
  }

  /// Whether an expression is an array literal (possibly grouped).
  fn is_array_literal(expr: &Expr) -> bool {
    match expr {
      Expr::ArrayLiteral(_) => true,
      Expr::Grouped(inner) => Self::is_array_literal(inner),
      _ => false,
    }
  }

  /// Whether `expr` is `nothing`, possibly parenthesised.
  fn is_nothing_expression(expr: &Expr) -> bool {
    match expr {
      Expr::NothingExpr => true,
      Expr::Grouped(inner) => Self::is_nothing_expression(inner),
      _ => false,
    }
  }

  /// The optional operand of `optional == nothing` / `optional != nothing`,
  /// with `true` when the comparison means "is absent" (`==`).
  fn optional_nothing_operand<'b>(&self, bin: &'b BinaryExpr) -> Option<(&'b Expr, bool)> {
    if !matches!(bin.operator, BinaryOp::Eq | BinaryOp::NotEq) {
      return None;
    }
    let (other, absent_is_true) = match (
      Self::is_nothing_expression(&bin.left),
      Self::is_nothing_expression(&bin.right),
    ) {
      (true, false) => (&*bin.right, bin.operator == BinaryOp::Eq),
      (false, true) => (&*bin.left, bin.operator == BinaryOp::Eq),
      _ => return None,
    };
    let other_type = self.lookup_expr_type(other);
    // `lookup_expr_type` renders `nothing` itself as "?"; that is not an
    // optional operand to test.
    if other_type == "?" || !TypeInference::is_optional_type(&other_type) {
      return None;
    }
    Some((other, absent_is_true))
  }

  /// Lower `optional == nothing` / `optional != nothing` to a presence test on
  /// the optional tag (LDP-0003 §3.1.2). It is the expression form of
  /// `has no value` / `has value`, and it reads the tag through `ExtractField`,
  /// which handles both runtime optional representations.
  fn try_generate_optional_nothing_comparison(
    &mut self,
    bin: &BinaryExpr,
  ) -> CompileResult<Option<ValueId>> {
    let Some((other, absent_is_true)) = self.optional_nothing_operand(bin) else {
      return Ok(None);
    };
    let value = self.try_generate_expr(other)?;
    let IrType::Optional(inner) = self.get_value_type(value) else {
      return Err(CompileError::Generic(format!(
        "'{}' compared with `nothing` must have an optional type (LDP-0003 §3.1.2)",
        ExpressionAnalyzer::expr_to_string(other)
      )));
    };
    let tag = self.extract_optional_tag(value, &inner);
    let false_value = self.builder.const_bool(false);
    Ok(Some(if absent_is_true {
      self.builder.eq(tag, false_value)
    } else {
      self.builder.ne(tag, false_value)
    }))
  }

  /// The rank an array literal builds by itself: one level per literal layer,
  /// plus the layer a fill literal supplies. `None` when there is no literal.
  fn literal_array_rank(expr: &Expr) -> Option<u64> {
    match expr {
      Expr::ArrayLiteral(literal) => {
        let inner = if let Some(fill) = literal.fill.as_deref() {
          // A scalar fill contributes no extra rank.
          Self::literal_array_rank(fill).map_or(0, |rank| rank)
        } else {
          let mut deepest = 0;
          for element in &literal.elements {
            if let Some(rank) = Self::literal_array_rank(element) {
              deepest = deepest.max(rank);
            }
          }
          deepest
        };
        Some(1 + inner)
      }
      Expr::Grouped(inner) => Self::literal_array_rank(inner),
      _ => None,
    }
  }

  /// Resolve one operand of an array operation to its descriptor address and
  /// array type. A literal takes `hint` (the other operand's array type, or the
  /// declaration's) and is materialised as an owned statement temporary; its
  /// own nesting decides the rank, so `matrix * [1, 2]` types the literal as a
  /// rank-1 array of the matrix's element type.
  fn resolve_array_operand(
    &mut self,
    expr: &Expr,
    hint: Option<&IrType>,
  ) -> CompileResult<ResolvedArrayOperand> {
    if let Some(storage) = self.dynamic_array_storage(expr)? {
      return Ok(Some(storage));
    }
    if !Self::is_array_literal(expr) {
      return Ok(None);
    }
    let Some(hint_type) = hint.cloned() else {
      return Ok(None);
    };
    let Some((element, hint_rank)) = hint_type.dynamic_array_element_and_rank() else {
      return Ok(None);
    };
    let rank = match Self::literal_array_rank(expr) {
      Some(rank) => rank,
      // No measurable nesting: build the literal at the hint's rank.
      None => hint_rank,
    };
    let array_type = IrType::dynamic_array(element.clone(), rank);
    let value = self.try_generate_expr_with_resolved_type(expr, Some(&array_type))?;
    let slot = self.builder.alloca(array_type.clone());
    self.builder.store(value, slot);
    self.register_owned_temp_as(value, array_type.clone());
    Ok(Some((slot, array_type)))
  }

  /// Resolve both operands of an array operation. A literal operand takes the
  /// other operand's array type, or `type_hint` when both are literals. Either
  /// side may be `None`: it is then not an array (a scalar operand, or a scalar
  /// literal).
  fn resolve_array_binary_operands(
    &mut self,
    bin: &BinaryExpr,
    type_hint: Option<&IrType>,
  ) -> CompileResult<(ResolvedArrayOperand, ResolvedArrayOperand)> {
    let mut left = self.resolve_array_operand(&bin.left, type_hint)?;
    let mut right = self.resolve_array_operand(&bin.right, type_hint)?;
    let resolved_hint = left
      .as_ref()
      .map(|(_, array_type)| array_type.clone())
      .or_else(|| right.as_ref().map(|(_, array_type)| array_type.clone()));
    if left.is_none() {
      left = self.resolve_array_operand(&bin.left, resolved_hint.as_ref())?;
    }
    if right.is_none() {
      right = self.resolve_array_operand(&bin.right, resolved_hint.as_ref())?;
    }
    Ok((left, right))
  }

  /// Generate an element-wise array operation, a scalar × array product, a
  /// dot or cross product, or a deep array comparison (LDP-0003 §3.7, §3.1.2).
  ///
  /// The result is a fresh descriptor whose payload this statement owns until a
  /// binding or a container claims it (a scalar result for the dot product).
  fn try_generate_array_binary(
    &mut self,
    bin: &BinaryExpr,
    type_hint: Option<&IrType>,
  ) -> CompileResult<ValueId> {
    match bin.operator {
      BinaryOp::Eq | BinaryOp::NotEq => return self.emit_array_equality(bin, type_hint),
      BinaryOp::Dot => {
        let vector_hint = Self::literal_vector_hint(type_hint);
        return self.emit_array_dot(bin, vector_hint.as_ref());
      }
      BinaryOp::Cross => {
        let vector_hint = Self::literal_vector_hint(type_hint);
        return self.emit_array_cross(bin, vector_hint.as_ref());
      }
      _ => {}
    }

    let left_type_str = self.lookup_expr_type(&bin.left);
    let right_type_str = self.lookup_expr_type(&bin.right);
    let (left_operand, right_operand) = self.resolve_array_binary_operands(bin, type_hint)?;
    let left_is_array = left_operand.is_some();
    let right_is_array = right_operand.is_some();
    if !left_is_array && !right_is_array {
      return Err(CompileError::Generic(format!(
        "{} has no array operand to operate on",
        TypeChecker::operator_name(&bin.operator)
      )));
    }

    // Two arrays of `*` are a matrix product, never an element-wise product
    // (LDP-0003 §3.7).
    if bin.operator == BinaryOp::Mul && left_is_array && right_is_array {
      let (Some(left), Some(right)) = (&left_operand, &right_operand) else {
        return Err(CompileError::Generic(
          "matrix multiplication needs two array operands".to_string(),
        ));
      };
      return self.emit_matrix_product(left, right, &bin.location);
    }

    // The array operand supplies the result's element type, rank, and shape.
    let (array_descriptor, array_type) = if left_is_array {
      match &left_operand {
        Some(storage) => storage.clone(),
        None => ice!("left operand was resolved as an array above"),
      }
    } else {
      match &right_operand {
        Some(storage) => storage.clone(),
        None => ice!("right operand was resolved as an array above"),
      }
    };
    let (element, rank) = match array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{array_type}'"),
    };
    if rank == 0 {
      return Err(CompileError::Generic(
        "an array result needs a rank of at least 1".to_string(),
      ));
    }
    let array_pointer = self.load_descriptor_word(array_descriptor, rank, "ptr", IrType::raw_ptr());
    let extents = self.load_descriptor_extents(array_descriptor, rank);

    // Element-wise operations pair the operands element by element, so the
    // shapes must be equal. The analyzer rejects every statically knowable
    // mismatch; a runtime extent is checked here, before any element is read
    // (LDP-0003 §3.7).
    let (left_source, right_source): (ElementSource, ElementSource) =
      if left_is_array && right_is_array {
        let (right_descriptor, right_array_type) = match &right_operand {
          Some(storage) => storage.clone(),
          None => ice!("right operand was resolved as an array above"),
        };
        let (right_element, right_rank) = match right_array_type.dynamic_array_element_and_rank() {
          Some((element, rank)) => (element.clone(), rank),
          None => ice!("array operand has the non-array type '{right_array_type}'"),
        };
        if right_rank != rank || right_element != element {
          return Err(CompileError::Generic(format!(
            "element-wise array operands must share a rank and element type; got \
             '{array_type}' and '{right_array_type}'"
          )));
        }
        let right_extents = self.load_descriptor_extents(right_descriptor, right_rank);
        for (left_extent, right_extent) in extents.iter().zip(right_extents.iter()) {
          let equal = self.builder.eq(*left_extent, *right_extent);
          self.builder.fail_unless(
            equal,
            format!(
              "element-wise {} requires identical dimensions ({left_type_str} vs \
               {right_type_str})",
              TypeChecker::operator_name(&bin.operator)
            ),
            bin.location.source_file.clone(),
            bin.location.line as i64,
            bin.location.col as i64,
          );
        }
        let right_pointer =
          self.load_descriptor_word(right_descriptor, right_rank, "ptr", IrType::raw_ptr());
        (
          ElementSource::Array(array_pointer),
          ElementSource::Array(right_pointer),
        )
      } else if bin.operator == BinaryOp::Mul {
        // Scalar × array: the scalar is loop-invariant and follows the element
        // type (no implicit conversion, LDP-0003 §3.7).
        let scalar_expr = if left_is_array { &bin.right } else { &bin.left };
        let scalar = self.try_generate_expr_with_resolved_type(scalar_expr, Some(&element))?;
        let scalar_type = self.get_value_type(scalar);
        if scalar_type != element {
          return Err(CompileError::Generic(format!(
            "scalar × array needs the scalar's type to equal the element type; got \
             '{scalar_type}' and '{element}'"
          )));
        }
        if left_is_array {
          (
            ElementSource::Array(array_pointer),
            ElementSource::Scalar(scalar),
          )
        } else {
          (
            ElementSource::Scalar(scalar),
            ElementSource::Array(array_pointer),
          )
        }
      } else {
        return Err(CompileError::Generic(format!(
          "{} is not an array operation with these operands",
          TypeChecker::operator_name(&bin.operator)
        )));
      };

    let (pointer_slot, count) = self.allocate_array_result(&extents, &element, &bin.location)?;
    let result_pointer = self.builder.load(pointer_slot, IrType::raw_ptr());
    self.emit_element_operation_loop(
      left_source,
      right_source,
      result_pointer,
      count,
      &element,
      &bin.operator,
      &bin.location,
    )?;
    let result =
      self.build_array_result_descriptor(pointer_slot, &extents, count, rank, &array_type);
    self.register_owned_temp_as(result, array_type);
    Ok(result)
  }

  /// Allocate a zero-product-aware payload for an array result.
  ///
  /// Returns the slot that holds the payload pointer and the total element
  /// count. A zero count allocates nothing and keeps a null pointer, which is
  /// the zero-product rule (LDP-0003 §2.1.8).
  fn allocate_array_result(
    &mut self,
    extents: &[ValueId],
    element: &IrType,
    location: &SourceLocation,
  ) -> CompileResult<(ValueId, ValueId)> {
    let count = self.emit_product(extents, location);
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot build an array result whose element type '{element}' has size {element_size}"
      )));
    }
    let pointer_slot = self.builder.alloca(IrType::raw_ptr());
    let zero = self.builder.const_uint(IrType::U64, 0);
    let is_empty = self.builder.eq(count, zero);
    let empty_block = self.builder.create_block("array.op.empty");
    let alloc_block = self.builder.create_block("array.op.alloc");
    let merge_block = self.builder.create_block("array.op.payload");
    self.builder.cond_br(is_empty, empty_block, alloc_block);

    self.builder.position_at(empty_block);
    let null = self.builder.const_null();
    self.builder.store(null, pointer_slot);
    self.builder.br(merge_block);

    self.builder.position_at(alloc_block);
    let element_size_value = self.builder.const_uint(IrType::U64, element_size as u64);
    let bytes = self.builder.checked_mul(
      count,
      element_size_value,
      IrType::U64,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
    let allocation = self.emit_checked_alloc(bytes, "building an array result", location)?;
    self.builder.store(allocation, pointer_slot);
    self.builder.br(merge_block);

    self.builder.position_at(merge_block);
    Ok((pointer_slot, count))
  }

  /// The loop that applies one scalar operation to each element pair.
  ///
  /// An array source supplies one element per iteration; a scalar source is
  /// loop-invariant (scalar × array), which is the only mixed form §3.7 defines.
  #[allow(clippy::too_many_arguments)]
  fn emit_element_operation_loop(
    &mut self,
    left: ElementSource,
    right: ElementSource,
    result_pointer: ValueId,
    count: ValueId,
    element: &IrType,
    operator: &BinaryOp,
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot operate element-wise on '{element}': element size {element_size} is not positive"
      )));
    }
    let cursor = self.builder.alloca(IrType::I64);
    let zero_index = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    let stride = self.builder.const_int(IrType::I64, element_size);
    let count = self.builder.bitcast(count, IrType::I64);
    self.builder.store(zero_index, cursor);

    let condition_block = self.builder.create_block("array.op.cond");
    let body_block = self.builder.create_block("array.op.body");
    let exit_block = self.builder.create_block("array.op.exit");
    self.builder.br(condition_block);

    self.builder.position_at(condition_block);
    let index = self.builder.load(cursor, IrType::I64);
    let more = self.builder.lt(index, count);
    self.builder.cond_br(more, body_block, exit_block);

    self.builder.position_at(body_block);
    let index = self.builder.load(cursor, IrType::I64);
    let offset = self.builder.mul(index, stride, IrType::I64);
    let left_value = self.element_operand_value(left, offset, element);
    let right_value = self.element_operand_value(right, offset, element);
    let result =
      self.emit_scalar_element_operation(left_value, right_value, operator, element, location)?;
    let result_address = self.builder.add(result_pointer, offset, IrType::raw_ptr());
    self.builder.store(result, result_address);
    let index = self.builder.load(cursor, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, cursor);
    self.builder.br(condition_block);

    self.builder.position_at(exit_block);
    Ok(())
  }

  /// One operand's value for an element at `offset` bytes into the payload.
  fn element_operand_value(
    &mut self,
    source: ElementSource,
    offset: ValueId,
    element: &IrType,
  ) -> ValueId {
    match source {
      ElementSource::Array(payload) => {
        let address = self.builder.add(payload, offset, IrType::raw_ptr());
        self.builder.load(address, element.clone())
      }
      ElementSource::Scalar(value) => value,
    }
  }

  /// One element's arithmetic, with the scalar operator's own checks.
  fn emit_scalar_element_operation(
    &mut self,
    left: ValueId,
    right: ValueId,
    operator: &BinaryOp,
    element: &IrType,
    location: &SourceLocation,
  ) -> CompileResult<ValueId> {
    Ok(match operator {
      BinaryOp::Add => self.emit_int_add(left, right, element.clone(), location),
      BinaryOp::Sub => self.emit_int_sub(left, right, element.clone(), location),
      BinaryOp::Mul => self.emit_int_mul(left, right, element.clone(), location),
      BinaryOp::HadamardDiv => {
        self.emit_element_zero_check(right, "division by zero", location);
        self.builder.div(left, right, element.clone())
      }
      BinaryOp::Mod => {
        self.emit_element_zero_check(right, "modulo by zero", location);
        self.builder.rem(left, right, element.clone())
      }
      other => {
        return Err(CompileError::Generic(format!(
          "{} is not an element-wise array operator",
          TypeChecker::operator_name(other)
        )));
      }
    })
  }

  /// The scalar path's zero check, applied to one element of the divisor.
  fn emit_element_zero_check(
    &mut self,
    divisor: ValueId,
    message: &str,
    location: &SourceLocation,
  ) {
    self.builder.zero_check(
      divisor,
      message,
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );
  }

  /// Build the result descriptor value from the payload pointer and the operand's
  /// extents. A rank-1 result is compact, so its capacity equals its count.
  fn build_array_result_descriptor(
    &mut self,
    pointer_slot: ValueId,
    extents: &[ValueId],
    count: ValueId,
    rank: u64,
    array_type: &IrType,
  ) -> ValueId {
    let fields = match crate::ir::dynamic_array_descriptor_fields(rank) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank {rank}"),
    };
    let pointer = self.builder.load(pointer_slot, IrType::raw_ptr());
    let mut words = Vec::with_capacity(fields.len());
    for field in &fields {
      match field.name.as_str() {
        "ptr" => words.push(pointer),
        "rank" => {
          let rank_value = self.builder.const_uint(IrType::U64, rank);
          words.push(rank_value);
        }
        "capacity" => words.push(count),
        "count" => words.push(extents[0]),
        name => {
          // `count_<dimension>` (1-based, LDP-0003 §4.2.4). Every other field
          // name would mean the descriptor layout and this builder disagree.
          let digits = match name.strip_prefix("count_") {
            Some(digits) => digits,
            None => ice!("rank-{rank} descriptor has an unexpected field '{name}'"),
          };
          let dimension: usize = match digits.parse() {
            Ok(dimension) => dimension,
            Err(_) => ice!("rank-{rank} descriptor field '{name}' is not a count"),
          };
          match extents.get(dimension.saturating_sub(1)) {
            Some(extent) => words.push(*extent),
            None => ice!("rank-{rank} descriptor has no extent for '{name}'"),
          }
        }
      }
    }
    self
      .builder
      .build_dynamic_array_value(array_type.clone(), words)
  }

  /// Deep array equality: the counts, then the elements with their own `==`
  /// (LDP-0003 §3.1.2). `!=` is the negation.
  fn emit_array_equality(
    &mut self,
    bin: &BinaryExpr,
    type_hint: Option<&IrType>,
  ) -> CompileResult<ValueId> {
    let (left_operand, right_operand) = self.resolve_array_binary_operands(bin, type_hint)?;
    let (Some((left_descriptor, left_array_type)), Some((right_descriptor, right_array_type))) =
      (left_operand, right_operand)
    else {
      return Err(CompileError::Generic(format!(
        "array equality needs two array operands; got '{}' and '{}'",
        self.lookup_expr_type(&bin.left),
        self.lookup_expr_type(&bin.right)
      )));
    };
    let (element, rank) = match left_array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{left_array_type}'"),
    };
    if let Some((right_element, right_rank)) = right_array_type.dynamic_array_element_and_rank()
      && (right_element != &element || right_rank != rank)
    {
      return Err(CompileError::Generic(format!(
        "array equality needs the same element type and rank; got '{left_array_type}' and \
         '{right_array_type}'"
      )));
    }

    let left_extents = self.load_descriptor_extents(left_descriptor, rank);
    let right_extents = self.load_descriptor_extents(right_descriptor, rank);
    let count = self.emit_product(&left_extents, &bin.location);

    // The extents are compared first; the element walk runs only when they are
    // equal, so a shape mismatch never reads past either payload.
    let mut same_shape = self.builder.const_bool(true);
    for (left_extent, right_extent) in left_extents.iter().zip(right_extents.iter()) {
      let equal = self.builder.eq(*left_extent, *right_extent);
      same_shape = self.builder.and(same_shape, equal);
    }

    let result_slot = self.builder.alloca(IrType::Bool);
    let initially_false = self.builder.const_bool(false);
    self.builder.store(initially_false, result_slot);

    let compare_block = self.builder.create_block("array.eq.compare");
    let done_block = self.builder.create_block("array.eq.done");
    self.builder.cond_br(same_shape, compare_block, done_block);

    self.builder.position_at(compare_block);
    let left_pointer = self.load_descriptor_word(left_descriptor, rank, "ptr", IrType::raw_ptr());
    let right_pointer = self.load_descriptor_word(right_descriptor, rank, "ptr", IrType::raw_ptr());
    let element_size = self.ir_type_size(&element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot compare arrays of '{element}': element size {element_size} is not positive"
      )));
    }
    let all_equal_slot = self.builder.alloca(IrType::Bool);
    let initially_equal = self.builder.const_bool(true);
    self.builder.store(initially_equal, all_equal_slot);
    let cursor = self.builder.alloca(IrType::I64);
    let zero_index = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    let stride = self.builder.const_int(IrType::I64, element_size);
    let count_index = self.builder.bitcast(count, IrType::I64);
    self.builder.store(zero_index, cursor);

    let condition_block = self.builder.create_block("array.eq.cond");
    let body_block = self.builder.create_block("array.eq.body");
    let exit_block = self.builder.create_block("array.eq.exit");
    self.builder.br(condition_block);

    self.builder.position_at(condition_block);
    let index = self.builder.load(cursor, IrType::I64);
    let more = self.builder.lt(index, count_index);
    self.builder.cond_br(more, body_block, exit_block);

    self.builder.position_at(body_block);
    let index = self.builder.load(cursor, IrType::I64);
    let offset = self.builder.mul(index, stride, IrType::I64);
    let left_address = self.builder.add(left_pointer, offset, IrType::raw_ptr());
    let right_address = self.builder.add(right_pointer, offset, IrType::raw_ptr());
    let left_value = self.builder.load(left_address, element.clone());
    let right_value = self.builder.load(right_address, element.clone());
    let elements_equal = self.builder.eq(left_value, right_value);
    let so_far = self.builder.load(all_equal_slot, IrType::Bool);
    let all_equal = self.builder.and(so_far, elements_equal);
    self.builder.store(all_equal, all_equal_slot);
    let index = self.builder.load(cursor, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, cursor);
    self.builder.br(condition_block);

    self.builder.position_at(exit_block);
    let all_equal = self.builder.load(all_equal_slot, IrType::Bool);
    self.builder.store(all_equal, result_slot);
    self.builder.br(done_block);

    self.builder.position_at(done_block);
    let equal = self.builder.load(result_slot, IrType::Bool);
    Ok(match bin.operator {
      BinaryOp::NotEq => self.builder.not(equal),
      _ => equal,
    })
  }

  /// Resolve the two rank-1 numeric arrays a dot or cross product takes, and
  /// return their payload pointers, element type, and live counts.
  #[allow(clippy::type_complexity)]
  fn resolve_vector_operands(
    &mut self,
    bin: &BinaryExpr,
    type_hint: Option<&IrType>,
    operator: &str,
  ) -> CompileResult<(ValueId, ValueId, IrType, ValueId, ValueId)> {
    let (left_operand, right_operand) = self.resolve_array_binary_operands(bin, type_hint)?;
    let (Some((left_descriptor, left_array_type)), Some((right_descriptor, right_array_type))) =
      (left_operand, right_operand)
    else {
      return Err(CompileError::Generic(format!(
        "{operator} needs two array operands; got '{}' and '{}'",
        self.lookup_expr_type(&bin.left),
        self.lookup_expr_type(&bin.right)
      )));
    };
    let (element, left_rank) = match left_array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{left_array_type}'"),
    };
    let (right_element, right_rank) = match right_array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{right_array_type}'"),
    };
    if left_rank != 1 || right_rank != 1 || right_element != element {
      return Err(CompileError::Generic(format!(
        "{operator} needs two rank-1 arrays of the same element type; got '{left_array_type}' \
         and '{right_array_type}'"
      )));
    }
    let left_pointer = self.load_descriptor_word(left_descriptor, 1, "ptr", IrType::raw_ptr());
    let right_pointer = self.load_descriptor_word(right_descriptor, 1, "ptr", IrType::raw_ptr());
    let left_count = self.load_descriptor_extent(left_descriptor, 1, 1);
    let right_count = self.load_descriptor_extent(right_descriptor, 1, 1);
    Ok((
      left_pointer,
      right_pointer,
      element,
      left_count,
      right_count,
    ))
  }

  /// The dot product of two rank-1 arrays: the sum of the pairwise products,
  /// carrying the product of the operand units (LDP-0003 §3.7).
  ///
  /// The count equality is the run-time length rule; the empty case is the
  /// additive identity of the element type, so two empty arrays give `0`.
  fn emit_array_dot(
    &mut self,
    bin: &BinaryExpr,
    type_hint: Option<&IrType>,
  ) -> CompileResult<ValueId> {
    let operator = TypeChecker::operator_name(&bin.operator);
    let (left_pointer, right_pointer, element, left_count, right_count) =
      self.resolve_vector_operands(bin, type_hint, operator)?;
    let equal = self.builder.eq(left_count, right_count);
    self.builder.fail_unless(
      equal,
      format!(
        "dot product requires equal element counts ({} vs {}; LDP-0003 §3.7)",
        self.lookup_expr_type(&bin.left),
        self.lookup_expr_type(&bin.right)
      ),
      bin.location.source_file.clone(),
      bin.location.line as i64,
      bin.location.col as i64,
    );

    let element_size = self.ir_type_size(&element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot take a dot product of '{element}': element size {element_size} is not positive"
      )));
    }
    let zero = self.const_zero_of(&element)?;
    let accumulator = self.builder.alloca(element.clone());
    self.builder.store(zero, accumulator);
    let cursor = self.builder.alloca(IrType::I64);
    let zero_index = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    let stride = self.builder.const_int(IrType::I64, element_size);
    let count = self.builder.bitcast(left_count, IrType::I64);
    self.builder.store(zero_index, cursor);

    let condition_block = self.builder.create_block("array.dot.cond");
    let body_block = self.builder.create_block("array.dot.body");
    let exit_block = self.builder.create_block("array.dot.exit");
    self.builder.br(condition_block);

    self.builder.position_at(condition_block);
    let index = self.builder.load(cursor, IrType::I64);
    let more = self.builder.lt(index, count);
    self.builder.cond_br(more, body_block, exit_block);

    self.builder.position_at(body_block);
    let index = self.builder.load(cursor, IrType::I64);
    let offset = self.builder.mul(index, stride, IrType::I64);
    let left_address = self.builder.add(left_pointer, offset, IrType::raw_ptr());
    let right_address = self.builder.add(right_pointer, offset, IrType::raw_ptr());
    let left_value = self.builder.load(left_address, element.clone());
    let right_value = self.builder.load(right_address, element.clone());
    let product = self.emit_int_mul(left_value, right_value, element.clone(), &bin.location);
    let so_far = self.builder.load(accumulator, element.clone());
    let sum = self.emit_int_add(so_far, product, element.clone(), &bin.location);
    self.builder.store(sum, accumulator);
    let index = self.builder.load(cursor, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, cursor);
    self.builder.br(condition_block);

    self.builder.position_at(exit_block);
    Ok(self.builder.load(accumulator, element))
  }

  /// The cross product of two rank-1 arrays of exactly three elements each
  /// (LDP-0003 §3.7). The result is a fresh three-element array; the units
  /// multiply, which is the element operation's rule.
  fn emit_array_cross(
    &mut self,
    bin: &BinaryExpr,
    type_hint: Option<&IrType>,
  ) -> CompileResult<ValueId> {
    let operator = TypeChecker::operator_name(&bin.operator);
    let (left_pointer, right_pointer, element, left_count, right_count) =
      self.resolve_vector_operands(bin, type_hint, operator)?;

    // Exactly three elements on both sides; the analyzer rejects a statically
    // known length, so this is the run-time half of the same rule.
    let three = self.builder.const_uint(IrType::U64, 3);
    for count in [left_count, right_count] {
      let is_three = self.builder.eq(count, three);
      self.builder.fail_unless(
        is_three,
        "cross product requires exactly 3 elements on both sides (LDP-0003 §3.7)",
        bin.location.source_file.clone(),
        bin.location.line as i64,
        bin.location.col as i64,
      );
    }

    let element_size = self.ir_type_size(&element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot take a cross product of '{element}': element size {element_size} is not positive"
      )));
    }
    // Read the six components once (1-based order a1..a3, b1..b3).
    let mut left = Vec::with_capacity(3);
    let mut right = Vec::with_capacity(3);
    for component in 0..3i64 {
      let offset = self
        .builder
        .const_int(IrType::I64, component * element_size);
      let left_address = self.builder.add(left_pointer, offset, IrType::raw_ptr());
      let right_address = self.builder.add(right_pointer, offset, IrType::raw_ptr());
      left.push(self.builder.load(left_address, element.clone()));
      right.push(self.builder.load(right_address, element.clone()));
    }

    // c1 = a2·b3 − a3·b2, c2 = a3·b1 − a1·b3, c3 = a1·b2 − a2·b1.
    let mut components = Vec::with_capacity(3);
    for (lhs, rhs) in [(1usize, 2usize), (2, 0), (0, 1)] {
      let first = self.emit_int_mul(left[lhs], right[rhs], element.clone(), &bin.location);
      let second = self.emit_int_mul(left[rhs], right[lhs], element.clone(), &bin.location);
      components.push(self.emit_int_sub(first, second, element.clone(), &bin.location));
    }

    let extents = [three];
    let (pointer_slot, count) = self.allocate_array_result(&extents, &element, &bin.location)?;
    let result_pointer = self.builder.load(pointer_slot, IrType::raw_ptr());
    for (component, value) in components.into_iter().enumerate() {
      let offset = self
        .builder
        .const_int(IrType::I64, component as i64 * element_size);
      let address = self.builder.add(result_pointer, offset, IrType::raw_ptr());
      self.builder.store(value, address);
    }
    let result_type = IrType::dynamic_array(element, 1);
    let result = self.build_array_result_descriptor(pointer_slot, &extents, count, 1, &result_type);
    self.register_owned_temp_as(result, result_type);
    Ok(result)
  }

  /// The additive identity of an array element type, used as the dot product's
  /// initial accumulator (two empty arrays therefore yield `0`).
  fn const_zero_of(&mut self, element: &IrType) -> CompileResult<ValueId> {
    match element {
      IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64 => {
        Ok(self.builder.const_int(element.clone(), 0))
      }
      IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 => {
        Ok(self.builder.const_uint(element.clone(), 0))
      }
      IrType::F16 | IrType::F32 | IrType::F64 => Ok(self.builder.const_float(element.clone(), 0.0)),
      other => Err(CompileError::Generic(format!(
        "'{other}' has no additive identity, so it cannot be a dot-product element type"
      ))),
    }
  }

  /// Matrix multiplication (LDP-0003 §3.7): rank-2 × rank-2 gives a rank-2
  /// result, rank-2 × rank-1 gives a rank-1 result.
  ///
  /// The inner extents must agree; the check runs before any element is read.
  /// A zero inner extent is valid and produces the additive identity, because
  /// the inner sum is empty (the empty-sum convention).
  fn emit_matrix_product(
    &mut self,
    left: &(ValueId, IrType),
    right: &(ValueId, IrType),
    location: &SourceLocation,
  ) -> CompileResult<ValueId> {
    let (left_descriptor, left_array_type) = left;
    let (right_descriptor, right_array_type) = right;
    let (element, left_rank) = match left_array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{left_array_type}'"),
    };
    let (right_element, right_rank) = match right_array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{right_array_type}'"),
    };
    if left_rank != 2
      || !matches!(right_rank, 1 | 2)
      || right_element != element
      || !element.is_numeric()
    {
      return Err(CompileError::Generic(format!(
        "matrix multiplication needs a rank-2 array times a rank-1 or rank-2 array of the \
         same numeric element type; got '{}' and '{}'",
        self.ir_type_to_source_spelling(left_array_type),
        self.ir_type_to_source_spelling(right_array_type)
      )));
    }
    let element_size = self.ir_type_size(&element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot multiply matrices of '{element}': element size {element_size} is not positive"
      )));
    }

    let left_extents = self.load_descriptor_extents(*left_descriptor, 2);
    let right_extents = self.load_descriptor_extents(*right_descriptor, right_rank);
    let rows = left_extents[0];
    let left_columns = left_extents[1];
    let inner_extent = left_columns;
    let right_inner = right_extents[0];
    let inner_equal = self.builder.eq(inner_extent, right_inner);
    self.builder.fail_unless(
      inner_equal,
      format!(
        "matrix multiplication requires the left column extent to equal the right \
         row/vector extent ('{}' times '{}'; LDP-0003 §3.7)",
        self.ir_type_to_source_spelling(left_array_type),
        self.ir_type_to_source_spelling(right_array_type)
      ),
      location.source_file.clone(),
      location.line as i64,
      location.col as i64,
    );

    let left_pointer = self.load_descriptor_word(*left_descriptor, 2, "ptr", IrType::raw_ptr());
    let right_pointer =
      self.load_descriptor_word(*right_descriptor, right_rank, "ptr", IrType::raw_ptr());
    let element_size_value = self.builder.const_int(IrType::I64, element_size);
    let rows_index = self.builder.bitcast(rows, IrType::I64);
    let left_columns_index = self.builder.bitcast(left_columns, IrType::I64);
    let inner_index = self.builder.bitcast(inner_extent, IrType::I64);

    if right_rank == 1 {
      // matrix × vector: one result element per matrix row.
      let extents = [rows];
      let (pointer_slot, count) = self.allocate_array_result(&extents, &element, location)?;
      let result_pointer = self.builder.load(pointer_slot, IrType::raw_ptr());
      let row = self.builder.alloca(IrType::I64);
      let zero_index = self.builder.const_int(IrType::I64, 0);
      let one = self.builder.const_int(IrType::I64, 1);
      self.builder.store(zero_index, row);
      let condition = self.builder.create_block("matrix.vec.cond");
      let body = self.builder.create_block("matrix.vec.body");
      let exit = self.builder.create_block("matrix.vec.exit");
      self.builder.br(condition);
      self.builder.position_at(condition);
      let index = self.builder.load(row, IrType::I64);
      let more = self.builder.lt(index, rows_index);
      self.builder.cond_br(more, body, exit);
      self.builder.position_at(body);
      let index = self.builder.load(row, IrType::I64);
      let sum = self.emit_inner_sum(
        left_pointer,
        left_columns_index,
        right_pointer,
        None,
        index,
        None,
        inner_index,
        &element,
        element_size_value,
        location,
      )?;
      let offset = self.builder.mul(index, element_size_value, IrType::I64);
      let address = self.builder.add(result_pointer, offset, IrType::raw_ptr());
      self.builder.store(sum, address);
      let index = self.builder.load(row, IrType::I64);
      let next = self.builder.add(index, one, IrType::I64);
      self.builder.store(next, row);
      self.builder.br(condition);
      self.builder.position_at(exit);
      let result_type = IrType::dynamic_array(element, 1);
      let result =
        self.build_array_result_descriptor(pointer_slot, &extents, count, 1, &result_type);
      self.register_owned_temp_as(result, result_type);
      return Ok(result);
    }

    // matrix × matrix: one result element per (row, column) cell.
    let columns = right_extents[1];
    let columns_index = self.builder.bitcast(columns, IrType::I64);
    let extents = [rows, columns];
    let (pointer_slot, count) = self.allocate_array_result(&extents, &element, location)?;
    let result_pointer = self.builder.load(pointer_slot, IrType::raw_ptr());
    let row = self.builder.alloca(IrType::I64);
    let column = self.builder.alloca(IrType::I64);
    let zero_index = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    self.builder.store(zero_index, row);
    let outer_condition = self.builder.create_block("matrix.outer.cond");
    let outer_body = self.builder.create_block("matrix.outer.body");
    let middle_condition = self.builder.create_block("matrix.mid.cond");
    let middle_body = self.builder.create_block("matrix.mid.body");
    let middle_exit = self.builder.create_block("matrix.mid.exit");
    let outer_exit = self.builder.create_block("matrix.outer.exit");
    self.builder.br(outer_condition);

    self.builder.position_at(outer_condition);
    let index = self.builder.load(row, IrType::I64);
    let more_rows = self.builder.lt(index, rows_index);
    self.builder.cond_br(more_rows, outer_body, outer_exit);

    self.builder.position_at(outer_body);
    self.builder.store(zero_index, column);
    self.builder.br(middle_condition);

    self.builder.position_at(middle_condition);
    let index = self.builder.load(column, IrType::I64);
    let more_columns = self.builder.lt(index, columns_index);
    self.builder.cond_br(more_columns, middle_body, middle_exit);

    self.builder.position_at(middle_body);
    let row_value = self.builder.load(row, IrType::I64);
    let column_value = self.builder.load(column, IrType::I64);
    let sum = self.emit_inner_sum(
      left_pointer,
      left_columns_index,
      right_pointer,
      Some(columns_index),
      row_value,
      Some(column_value),
      inner_index,
      &element,
      element_size_value,
      location,
    )?;
    // Cell offset: (row * columns + column) * element size.
    let cell = self.builder.mul(row_value, columns_index, IrType::I64);
    let cell = self.builder.add(cell, column_value, IrType::I64);
    let offset = self.builder.mul(cell, element_size_value, IrType::I64);
    let address = self.builder.add(result_pointer, offset, IrType::raw_ptr());
    self.builder.store(sum, address);
    let index = self.builder.load(column, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, column);
    self.builder.br(middle_condition);

    self.builder.position_at(middle_exit);
    let index = self.builder.load(row, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, row);
    self.builder.br(outer_condition);

    self.builder.position_at(outer_exit);
    let result_type = IrType::dynamic_array(element, 2);
    let result = self.build_array_result_descriptor(pointer_slot, &extents, count, 2, &result_type);
    self.register_owned_temp_as(result, result_type);
    Ok(result)
  }

  /// `transpose(m)`: a fresh compact rank-2 array with the two extents swapped
  /// (LDP-0003 §3.7). The source is preserved; an owning element type is
  /// deep-copied, so the result never aliases the source's buffers.
  fn try_generate_array_transpose(&mut self, fn_call: &FnCall) -> CompileResult<ValueId> {
    let Some(operand) = fn_call.arguments.first() else {
      return Err(CompileError::Generic(
        "`transpose` needs exactly one argument".to_string(),
      ));
    };
    let type_str = self.lookup_expr_type(operand);
    let Some((descriptor, array_type)) = self.dynamic_array_storage(operand)? else {
      return Err(CompileError::Generic(format!(
        "`transpose` needs a 2D array value; got '{type_str}'"
      )));
    };
    let (element, rank) = match array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{array_type}'"),
    };
    if rank != 2 {
      return Err(CompileError::Generic(format!(
        "`transpose` needs a rank-2 array; '{type_str}' has rank {rank}"
      )));
    }
    let extents = self.load_descriptor_extents(descriptor, 2);
    let rows = extents[0];
    let columns = extents[1];
    let element_size = self.ir_type_size(&element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot transpose '{element}': element size {element_size} is not positive"
      )));
    }

    let source_pointer = self.load_descriptor_word(descriptor, 2, "ptr", IrType::raw_ptr());
    let result_extents = [columns, rows];
    let (pointer_slot, count) =
      self.allocate_array_result(&result_extents, &element, &fn_call.location)?;
    let result_pointer = self.builder.load(pointer_slot, IrType::raw_ptr());
    let rows_index = self.builder.bitcast(rows, IrType::I64);
    let columns_index = self.builder.bitcast(columns, IrType::I64);
    let element_size_value = self.builder.const_int(IrType::I64, element_size);
    let copies_elements = self.type_owns_heap_data(&element);

    let row = self.builder.alloca(IrType::I64);
    let column = self.builder.alloca(IrType::I64);
    let zero_index = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    self.builder.store(zero_index, row);

    let outer_condition = self.builder.create_block("transpose.outer.cond");
    let outer_body = self.builder.create_block("transpose.outer.body");
    let middle_condition = self.builder.create_block("transpose.mid.cond");
    let middle_body = self.builder.create_block("transpose.mid.body");
    let middle_exit = self.builder.create_block("transpose.mid.exit");
    let outer_exit = self.builder.create_block("transpose.outer.exit");
    self.builder.br(outer_condition);

    self.builder.position_at(outer_condition);
    let index = self.builder.load(row, IrType::I64);
    let more_rows = self.builder.lt(index, rows_index);
    self.builder.cond_br(more_rows, outer_body, outer_exit);

    self.builder.position_at(outer_body);
    self.builder.store(zero_index, column);
    self.builder.br(middle_condition);

    self.builder.position_at(middle_condition);
    let index = self.builder.load(column, IrType::I64);
    let more_columns = self.builder.lt(index, columns_index);
    self.builder.cond_br(more_columns, middle_body, middle_exit);

    self.builder.position_at(middle_body);
    let row_value = self.builder.load(row, IrType::I64);
    let column_value = self.builder.load(column, IrType::I64);
    // Source cell (row, column) at (row * columns + column).
    let source_cell = self.builder.mul(row_value, columns_index, IrType::I64);
    let source_cell = self.builder.add(source_cell, column_value, IrType::I64);
    let source_offset = self
      .builder
      .mul(source_cell, element_size_value, IrType::I64);
    let source_address = self
      .builder
      .add(source_pointer, source_offset, IrType::raw_ptr());
    let value = self.builder.load(source_address, element.clone());
    let value = if copies_elements {
      self.emit_owned_value_copy(value, &element)
    } else {
      value
    };
    // Destination cell (column, row) at (column * rows + row).
    let destination_cell = self.builder.mul(column_value, rows_index, IrType::I64);
    let destination_cell = self.builder.add(destination_cell, row_value, IrType::I64);
    let destination_offset = self
      .builder
      .mul(destination_cell, element_size_value, IrType::I64);
    let destination_address =
      self
        .builder
        .add(result_pointer, destination_offset, IrType::raw_ptr());
    self.builder.store(value, destination_address);
    let index = self.builder.load(column, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, column);
    self.builder.br(middle_condition);

    self.builder.position_at(middle_exit);
    let index = self.builder.load(row, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, row);
    self.builder.br(outer_condition);

    self.builder.position_at(outer_exit);
    let result_type = IrType::dynamic_array(element, 2);
    let result =
      self.build_array_result_descriptor(pointer_slot, &result_extents, count, 2, &result_type);
    self.register_owned_temp_as(result, result_type);
    Ok(result)
  }

  /// `determinant(m)`: the determinant of a square rank-2 floating-point
  /// matrix (LDP-0003 §3.7).
  ///
  /// The elimination itself is the `Determinant` instruction, so every backend
  /// produces the same bits. Squareness is checked here because a runtime
  /// extent is only known once the descriptor exists; a statically known
  /// non-square shape has already been rejected by semantic analysis.
  fn try_generate_array_determinant(&mut self, fn_call: &FnCall) -> CompileResult<ValueId> {
    let (descriptor, element) = self.matrix_operand(fn_call, "determinant")?;
    Ok(self.builder.determinant(descriptor, element))
  }

  /// `inverse(m)`: the inverse of a square rank-2 floating-point matrix, as an
  /// optional that is absent when a pivot is exactly zero (LDP-0003 §3.7).
  fn try_generate_array_inverse(&mut self, fn_call: &FnCall) -> CompileResult<ValueId> {
    let (descriptor, element) = self.matrix_operand(fn_call, "inverse")?;
    let result_type = IrType::optional(IrType::dynamic_array(element.clone(), 2));
    let result = self
      .builder
      .inverse(descriptor, element, result_type.clone());
    // A present result owns a fresh descriptor, so the statement releases it
    // unless a consumer claims it (`register_owned_temp_as` skips the absent
    // case through the tag branch).
    self.register_owned_temp_as(result, result_type);
    Ok(result)
  }

  /// Resolve the single matrix operand of `determinant` / `inverse`: a rank-2
  /// array of floating-point elements whose runtime shape is square.
  ///
  /// Returns the descriptor's address and the element type, positioned in a
  /// block that runs only when the squareness check passed.
  fn matrix_operand(
    &mut self,
    fn_call: &FnCall,
    operation: &str,
  ) -> CompileResult<(ValueId, IrType)> {
    let Some(operand) = fn_call.arguments.first() else {
      return Err(CompileError::Generic(format!(
        "`{operation}` needs exactly one argument"
      )));
    };
    let type_str = self.lookup_expr_type(operand);
    let Some((descriptor, array_type)) = self.dynamic_array_storage(operand)? else {
      return Err(CompileError::Generic(format!(
        "`{operation}` needs a 2D array value; got '{type_str}'"
      )));
    };
    let (element, rank) = match array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{array_type}'"),
    };
    if rank != 2 {
      return Err(CompileError::Generic(format!(
        "`{operation}` needs a rank-2 array; '{type_str}' has rank {rank}"
      )));
    }
    if !matches!(element, IrType::F16 | IrType::F32 | IrType::F64) {
      return Err(CompileError::Generic(format!(
        "`{operation}` needs floating-point elements; '{element}' is not one \
         (LDP-0003 §3.7)"
      )));
    }

    let extents = self.load_descriptor_extents(descriptor, 2);
    let square = self.builder.eq(extents[0], extents[1]);
    let fail_block = self.builder.create_block("matrix.square.fail");
    let ok_block = self.builder.create_block("matrix.square.ok");
    self.builder.cond_br(square, ok_block, fail_block);

    self.builder.position_at(fail_block);
    self.emit_runtime_abort(&format!(
      "ERROR at {}:{}:{}: `{operation}` requires a square matrix, but the runtime shape is \
       not square (LDP-0003 §3.7)",
      fn_call.location.source_file, fn_call.location.line, fn_call.location.col
    ));

    self.builder.position_at(ok_block);
    Ok((descriptor, element))
  }

  /// The inner reduction `Σ_k left[row, k] · right[k]` of a matrix product.
  ///
  /// `right_columns` is `Some` for a rank-2 right operand (row-major stride) and
  /// `None` for a rank-1 one (contiguous). An empty `inner` leaves the
  /// accumulator at the additive identity, which is the empty-sum convention.
  #[allow(clippy::too_many_arguments)]
  fn emit_inner_sum(
    &mut self,
    left_pointer: ValueId,
    left_columns: ValueId,
    right_pointer: ValueId,
    right_columns: Option<ValueId>,
    row: ValueId,
    column: Option<ValueId>,
    inner: ValueId,
    element: &IrType,
    element_size: ValueId,
    location: &SourceLocation,
  ) -> CompileResult<ValueId> {
    let zero = self.const_zero_of(element)?;
    let accumulator = self.builder.alloca(element.clone());
    self.builder.store(zero, accumulator);
    let cursor = self.builder.alloca(IrType::I64);
    let zero_index = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    self.builder.store(zero_index, cursor);

    let condition = self.builder.create_block("matrix.inner.cond");
    let body = self.builder.create_block("matrix.inner.body");
    let exit = self.builder.create_block("matrix.inner.exit");
    self.builder.br(condition);

    self.builder.position_at(condition);
    let index = self.builder.load(cursor, IrType::I64);
    let more = self.builder.lt(index, inner);
    self.builder.cond_br(more, body, exit);

    self.builder.position_at(body);
    let index = self.builder.load(cursor, IrType::I64);
    // left[row, k] is at (row * left_columns + k) * element_size.
    let left_cell = self.builder.mul(row, left_columns, IrType::I64);
    let left_cell = self.builder.add(left_cell, index, IrType::I64);
    let left_offset = self.builder.mul(left_cell, element_size, IrType::I64);
    let left_address = self
      .builder
      .add(left_pointer, left_offset, IrType::raw_ptr());
    let left_value = self.builder.load(left_address, element.clone());
    // right[k, column] is at (k * right_columns + column) * element_size; a
    // vector's element k is at k * element_size.
    let right_cell = match (right_columns, column) {
      (Some(columns), Some(column)) => {
        let cell = self.builder.mul(index, columns, IrType::I64);
        self.builder.add(cell, column, IrType::I64)
      }
      _ => index,
    };
    let right_offset = self.builder.mul(right_cell, element_size, IrType::I64);
    let right_address = self
      .builder
      .add(right_pointer, right_offset, IrType::raw_ptr());
    let right_value = self.builder.load(right_address, element.clone());

    let product = self.emit_int_mul(left_value, right_value, element.clone(), location);
    let so_far = self.builder.load(accumulator, element.clone());
    let sum = self.emit_int_add(so_far, product, element.clone(), location);
    self.builder.store(sum, accumulator);
    let index = self.builder.load(cursor, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, cursor);
    self.builder.br(condition);

    self.builder.position_at(exit);
    Ok(self.builder.load(accumulator, element.clone()))
  }

  /// Component-wise unary operation on an array (LDP-0003 §3.7).
  fn try_generate_array_unary(&mut self, unary: &UnaryExpr) -> CompileResult<ValueId> {
    let type_str = self.lookup_expr_type(&unary.operand);
    let (descriptor, array_type) = match self.dynamic_array_storage(&unary.operand)? {
      Some(storage) => storage,
      None => ice!("array operand with type '{type_str}' has no storage to read"),
    };
    let (element, rank) = match array_type.dynamic_array_element_and_rank() {
      Some((element, rank)) => (element.clone(), rank),
      None => ice!("array operand has the non-array type '{array_type}'"),
    };
    let array_pointer = self.load_descriptor_word(descriptor, rank, "ptr", IrType::raw_ptr());
    let extents = self.load_descriptor_extents(descriptor, rank);

    let (pointer_slot, count) = self.allocate_array_result(&extents, &element, &unary.location)?;
    let result_pointer = self.builder.load(pointer_slot, IrType::raw_ptr());
    let element_size = self.ir_type_size(&element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot apply a unary operation element-wise to '{element}'"
      )));
    }
    let cursor = self.builder.alloca(IrType::I64);
    let zero_index = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    let stride = self.builder.const_int(IrType::I64, element_size);
    let count_index = self.builder.bitcast(count, IrType::I64);
    self.builder.store(zero_index, cursor);

    let condition_block = self.builder.create_block("array.unary.cond");
    let body_block = self.builder.create_block("array.unary.body");
    let exit_block = self.builder.create_block("array.unary.exit");
    self.builder.br(condition_block);

    self.builder.position_at(condition_block);
    let index = self.builder.load(cursor, IrType::I64);
    let more = self.builder.lt(index, count_index);
    self.builder.cond_br(more, body_block, exit_block);

    self.builder.position_at(body_block);
    let index = self.builder.load(cursor, IrType::I64);
    let offset = self.builder.mul(index, stride, IrType::I64);
    let source_address = self.builder.add(array_pointer, offset, IrType::raw_ptr());
    let value = self.builder.load(source_address, element.clone());
    let result = match &unary.operator {
      UnaryOp::Neg => self.emit_int_neg(value, element.clone(), &unary.location),
      UnaryOp::Not => self.builder.not(value),
      UnaryOp::Invert => self.builder.bit_not(value, element.clone()),
      other => {
        return Err(CompileError::Generic(format!(
          "'{other:?}' is not a component-wise array operator"
        )));
      }
    };
    let result_address = self.builder.add(result_pointer, offset, IrType::raw_ptr());
    self.builder.store(result, result_address);
    let index = self.builder.load(cursor, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, cursor);
    self.builder.br(condition_block);

    self.builder.position_at(exit_block);
    let result =
      self.build_array_result_descriptor(pointer_slot, &extents, count, rank, &array_type);
    self.register_owned_temp_as(result, array_type);
    Ok(result)
  }

  /// The IR function-pointer type of a resolved function record (T-023).
  fn function_record_ir_type(&self, record: &crate::semantic_analysis::FunctionRecord) -> IrType {
    let params = record
      .parameters
      .iter()
      .map(|param| self.type_name_to_ir_type(&param.type_annotation))
      .collect();
    let ret = self.type_string_to_ir_type(&record.return_type);
    IrType::fn_type(params, ret)
  }

  /// Generate code for a unary expression, handling type queries and pointer operations.
  fn generate_unary_expr(&mut self, unary: &UnaryExpr, resolved_type: Option<&IrType>) -> ValueId {
    match &unary.operator {
      UnaryOp::TypeOf => {
        // Type query: type of x
        // Returns a string representation of the type
        let type_str = self.lookup_expr_type(&unary.operand);
        self.builder.const_string(&type_str)
      }
      UnaryOp::SizeOf => {
        // `size of` reports the shallow content size in bytes (LDP-0003
        // §4.2.14): `.elements × sizeof(T)` for an array, `.bytes` for `text`
        // and `binary`. Other types keep the compile-time storage size.
        Self::unwrap_or_panic(self.generate_size_of(&unary.operand), "`size of`")
      }
      UnaryOp::UnitOf => {
        // The analyzer folds the operand's unit (it is the only pass with the
        // array-shape table that `determinant`'s unit rule needs) and records
        // the text by source location. IR generation must not recompute it
        // (T-046, LDP-0003 §4.2.14).
        let unit_str = match self
          .symbol_manager
          .and_then(|manager| manager.lookup_unit_of_fold(&unary.location))
        {
          Some(text) => text,
          // No fold is recorded when the analyzer did not visit this node;
          // fall back to the expression's recorded unit.
          None => self
            .lookup_expr_unit(&unary.operand)
            .map(|u| Self::bare_unit_text(&u))
            .unwrap_or_default(),
        };
        self.builder.const_string(&unit_str)
      }
      UnaryOp::PointerTo => {
        if let Some(qualified) = self
          .symbol_manager
          .and_then(|manager| manager.pointer_resolution(&unary.location))
        {
          let manager = match self.symbol_manager {
            Some(manager) => manager,
            None => ice!("pointer to function recorded without a symbol manager"),
          };
          let record = match manager.lookup_function_record(&qualified) {
            Ok(Some(record)) => record,
            _ => ice!("pointer to function '{}' has no function record", qualified),
          };
          let fn_ty = self.function_record_ir_type(&record);
          let target_name = Self::call_target_name(&record.simple_name, &record);
          let func_ref = if let Some(id) = self.builder.module().func_id(&target_name) {
            crate::ir::instructions::FuncRef::Id(id)
          } else {
            crate::ir::instructions::FuncRef::External(target_name)
          };
          return self.builder.fn_addr(func_ref, fn_ty);
        }
        // Pointer-to: &x
        // Returns the address of the operand (must be lvalue)
        self.generate_pointer_to(&unary.operand)
      }
      UnaryOp::RefTo => Self::unwrap_or_panic(self.generate_ref_to(&unary.operand), "`ref to`"),
      UnaryOp::CopyOf => Self::unwrap_or_panic(self.generate_copy_of(&unary.operand), "`copy of`"),
      UnaryOp::ValueAt => {
        Self::unwrap_or_panic(self.try_generate_value_at_read(unary), "`value at`")
      }
      UnaryOp::UnsafeValueAt => {
        // Unsafe value-at (pointer dereference): `unsafe value at p`
        // Dereferences a raw pointer, determining target type.
        //
        // Special case: `unsafe value at p unsafe bitcast` has AST structure
        // UnsafeValueAt(UnsafeBitcast(Identifier)). The `UnsafeBitcast` inside means
        // the load must use the pointer's ACTUAL target type, then bitcast.
        // Otherwise we'd load e.g. f64 memory as i64 (wrong representation).
        let is_unsafe_bitcast = matches!(&*unary.operand, Expr::Unary(inner)
          if matches!(inner.operator, UnaryOp::UnsafeBitcast));
        if is_unsafe_bitcast {
          let operand = self.generate_expr(&unary.operand);
          // Determine the actual pointer target type.
          // Priority: 1) pointer's IR type (e.g., Ptr(F64) → F64),
          // 2) symbol database pointer tracking, 3) fallback to resolved_type.
          let actual_target = {
            let ptr_type = self.get_value_type(operand);
            if let IrType::Ptr(inner) = &ptr_type
              && !matches!(inner.as_ref(), IrType::Void)
            {
              Some(inner.as_ref().clone())
            } else if let Some(manager) = &self.symbol_manager {
              Self::try_resolve_value_at_type(manager, &unary.operand, self)
            } else {
              None
            }
          };
          let load_type = match actual_target.clone().or_else(|| resolved_type.cloned()) {
            Some(ty) => ty,
            None => ice!(
              "`value at` could not determine the pointee type: neither the pointer's IR type, \
               the symbol table, nor the expression context supplied one — semantic analysis \
               should have rejected this expression"
            ),
          };
          let target_type = resolved_type.cloned().unwrap_or_else(|| load_type.clone());
          // Load with the actual type, then bitcast to the target type if different
          let ptr_type = self.get_value_type(operand);
          let load_val = if let IrType::Ptr(_) = ptr_type {
            self.builder.load(operand, load_type.clone())
          } else {
            operand
          };
          if load_type != target_type {
            self.builder.bitcast(load_val, target_type)
          } else {
            load_val
          }
        } else {
          let operand = self.generate_expr(&unary.operand);
          self.generate_value_at(operand, &unary.operand, resolved_type)
        }
      }
      UnaryOp::UnsafeBitcast => {
        // Unsafe bit reinterpretation. This arm is reached for the standalone
        // `unsafe bitcast <expr>` form (without `value at`), and now also for the
        // numeric `unsafe bitcast expr as T` form (AST: UnsafeBitcast(Conversion(expr, T))).
        //
        // For a numeric bitcast we generate the *inner* expression directly and
        // bitcast to `T`. Generating the `as T` conversion instead would emit a
        // value conversion (sext/zext/trunc or a same-width no-op) rather than a
        // bit reinterpretation, and a same-width no-op leaves the runtime tag stale.
        let (operand_val, target_ty) = match &*unary.operand {
          Expr::Conversion(conv) => {
            let val = self.generate_expr(&conv.operand);
            let target = self.type_name_to_ir_type(&conv.target_type);
            (val, Some(target))
          }
          _ => (self.generate_expr(&unary.operand), resolved_type.cloned()),
        };
        if let Some(target_ty) = target_ty {
          let src_ty = self.get_value_type(operand_val);
          if src_ty != target_ty {
            return self.builder.bitcast(operand_val, target_ty);
          }
        }
        operand_val
      }
      UnaryOp::ValueOf => {
        // value of expr: unwrap an optional value
        let operand = self.generate_expr(&unary.operand);
        let operand_is_temporary = self.is_statement_temp(operand);
        let opt_type = self.get_value_type(operand);
        if let IrType::Optional(inner) = &opt_type {
          let struct_name = crate::ir::optional_struct_name(inner);
          self.ensure_optional_struct(inner);
          let msg = format!(
            "unwrapped absent optional of type {}",
            self.ir_type_to_type_name_string(inner)
          );
          let unwrapped = self.builder.unwrap_optional(
            operand,
            &struct_name,
            inner.as_ref().clone(),
            msg,
            &unary.location.source_file,
            unary.location.line as i64,
            unary.location.col as i64,
          );
          // The payload of an optional rvalue dies with the statement, so an
          // owning payload is read out as an independent value (LDP-0003
          // §3.1.2).
          if operand_is_temporary && self.type_owns_heap_data(inner) {
            let copied = if matches!(inner.as_ref(), IrType::DynamicArray { .. }) {
              let frames = self.copy_frames.clone();
              self.emit_dynamic_array_deep_copy_guarded(unwrapped, inner, &frames)
            } else {
              self.emit_owned_value_copy(unwrapped, inner)
            };
            self.register_owned_temp_as(copied, inner.as_ref().clone());
            return copied;
          }
          unwrapped
        } else {
          // Not an optional — pass through (semantic analysis should catch this)
          operand
        }
      }
      // For other unary operators, generate operand and apply operation
      op => {
        // A component-wise unary operation on an array (LDP-0003 §3.7) is
        // resolved through the operand's storage, not as a scalar value.
        if matches!(op, UnaryOp::Neg | UnaryOp::Not | UnaryOp::Invert) {
          let operand_type = self.lookup_expr_type(&unary.operand);
          if TypeInference::dynamic_array_rank(&operand_type).is_some() {
            return Self::unwrap_or_panic(
              self.try_generate_array_unary(unary),
              "array unary operation",
            );
          }
        }
        // Pass the resolved type down to the operand so a negated literal
        // (`-5`) infers its bit width from context instead of tripping the
        // bare-literal `ice!` (a literal alone has no self-evident width).
        let operand = self.generate_expr_with_resolved_type(&unary.operand, resolved_type);
        self.generate_unary_op(operand, op, &unary.location)
      }
    }
  }

  /// Generate the shallow content size of an operand in bytes (LDP-0003 §4.2.14).
  ///
  /// Array → `.elements × sizeof(T)`; `text` → `.bytes` (encoded byte length,
  /// not `.chars`); `binary` → `.bytes`. Other types keep the compile-time
  /// storage size. A pure text literal is folded.
  fn generate_size_of(&mut self, operand: &Expr) -> CompileResult<ValueId> {
    // A pure text literal has a compile-time byte length.
    if let Some(bytes) = Self::text_literal_byte_len(operand) {
      return Ok(self.builder.const_uint(IrType::U64, bytes));
    }

    // A dynamic array's content size is a runtime fact: count × element size.
    if let Some((count, element_size)) = self.try_load_dynamic_array_count(operand)? {
      let element_size = self.builder.const_uint(IrType::U64, element_size);
      return Ok(
        self
          .builder
          .checked_mul(count, element_size, IrType::U64, String::new(), 0, 0),
      );
    }

    let type_str = self.lookup_expr_type(operand);

    // A reference is read through: `size of r` measures the target's content,
    // not the 8-byte reference value (LDP-0003 §3.1.4).
    let content_type = match TypeInference::strip_reference_prefix(&type_str) {
      Some((_readonly, inner)) => inner,
      None => type_str.as_str(),
    };

    if content_type == "text" || content_type == "binary" {
      return Ok(self.generate_memory_content_bytes(operand, content_type));
    }

    if is_array_type_str(content_type) {
      ice!(
        "`size of` on array expression with type '{}' has no descriptor to read",
        type_str
      );
    }

    // Scalars, structs, enums, and optionals keep their declared storage size,
    // from the same ABI layout the storage uses. `compute_type_size` cannot
    // answer for an aggregate — its table covers scalars and falls back to 8 —
    // which silently reported 8 bytes for every struct.
    if content_type == "unknown" {
      ice!(
        "`size of` reached IR generation with an untyped operand — semantic analysis should \
         have rejected it"
      );
    }
    let operand_ir_type = self.type_string_to_ir_type(content_type);
    let size = match self.builder.module().type_size(&operand_ir_type) {
      Some(size) => size,
      None => ice!("`size of` has no ABI layout for '{content_type}' — every named type has one"),
    };
    Ok(self.builder.const_uint(IrType::U64, size))
  }

  /// The encoded byte length of a pure text or binary literal, when it has no
  /// embedded values. `None` means the operand has to be evaluated.
  fn text_literal_byte_len(expr: &Expr) -> Option<u64> {
    let mut expr = expr;
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    if let Expr::BinaryLiteral(literal) = expr {
      return Some(literal.bytes.len() as u64);
    }
    let Expr::StringLiteral(literal) = expr else {
      return None;
    };
    let mut bytes = 0u64;
    for part in &literal.parts {
      match part {
        crate::ast::definitions::StringPart::Text(text) => bytes += text.node.len() as u64,
        crate::ast::definitions::StringPart::EmbeddedValue(_) => return None,
      }
    }
    Some(bytes)
  }

  /// Load the `.bytes` word of a `text` or `binary` value (its content size).
  ///
  /// A storage operand keeps ownership of its data. An rvalue (a call result or
  /// a string with embedded values) owns freshly allocated data that no variable
  /// will release, so the query frees it after reading the length.
  fn generate_memory_content_bytes(&mut self, operand: &Expr, type_name: &str) -> ValueId {
    let ir_type = match type_name {
      "text" => IrType::struct_ref("text"),
      "binary" => IrType::struct_ref("binary"),
      other => ice!("size of: unsupported content type '{other}'"),
    };
    let value = self.generate_expr_with_resolved_type(operand, Some(&ir_type));
    // Read through a reference: the descriptor the query needs is the target's,
    // not the 8-byte reference value (LDP-0003 §3.1.4).
    let value = if let IrType::Reference { target } = self.get_value_type(value) {
      self.load_reference_target(value, target.as_ref())
    } else {
      value
    };
    let value_type = self.get_value_type(value);
    let (data_ptr, bytes) = match &value_type {
      IrType::Ptr(_) => {
        let bytes_field = self.builder.get_field_ptr(value, type_name, 1);
        let bytes = self.builder.load(bytes_field, IrType::U64);
        let ptr_field = self.builder.get_field_ptr(value, type_name, 0);
        let ptr = self.builder.load(ptr_field, IrType::raw_ptr());
        (ptr, bytes)
      }
      IrType::Struct { name } if name == type_name => {
        let bytes = self.builder.extract_field(value, type_name, 1, IrType::U64);
        let ptr = self
          .builder
          .extract_field(value, type_name, 0, IrType::raw_ptr());
        (ptr, bytes)
      }
      other => ice!("size of: expected a '{type_name}' value, got '{other}'"),
    };
    // A reference borrows the origin's data, so the query never frees it.
    let borrows = self.expr_borrows_text_data(operand)
      || TypeInference::strip_reference_prefix(&self.lookup_expr_type(operand)).is_some();
    if !borrows {
      // An internally-copied temporary is this statement's to release; the free
      // below is that release.
      self.take_statement_temp(value);
      self
        .builder
        .call_void_named("__lale_free_pointer", vec![data_ptr]);
    }
    bytes
  }

  /// Generate code for a unary operation (basic arithmetic/logic ops).
  fn generate_unary_op(
    &mut self,
    operand: ValueId,
    op: &UnaryOp,
    location: &SourceLocation,
  ) -> ValueId {
    let operand_type = self.get_value_type(operand);

    match op {
      UnaryOp::Neg => self.emit_int_neg(operand, operand_type, location),
      UnaryOp::Not => self.builder.not(operand),
      UnaryOp::Invert => self.builder.bit_not(operand, operand_type),
      UnaryOp::TypeOf
      | UnaryOp::SizeOf
      | UnaryOp::UnitOf
      | UnaryOp::PointerTo
      | UnaryOp::RefTo
      | UnaryOp::CopyOf
      | UnaryOp::ValueAt
      | UnaryOp::UnsafeValueAt
      | UnaryOp::UnsafeBitcast
      | UnaryOp::ValueOf => {
        // These should be handled by generate_unary_expr
        unreachable!("Type query/pointer ops should be handled by generate_unary_expr")
      }
    }
  }

  /// Whether a by-value value of this IR type needs a recursive deep copy.
  /// `str`, structs, enums, optionals, and descriptors do; primitives and
  /// pointers are already bitwise/shallow.
  fn needs_deep_copy(ty: &IrType) -> bool {
    matches!(
      ty,
      IrType::Struct { .. }
        | IrType::Optional(_)
        | IrType::DynamicArray { .. }
        | IrType::Lexicon { .. }
    )
  }

  /// Whether a lexicon expression denotes stored storage (an lvalue) rather
  /// than a temporary. A by-value parameter copies an lvalue argument and
  /// moves an rvalue one (LDP-0005 §2.1, mirroring dynamic arrays).
  fn expr_is_lexicon_place(expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(_) | Expr::ArrayIndex(_) | Expr::MemberAccess(_) => true,
      Expr::Grouped(inner) => Self::expr_is_lexicon_place(inner),
      _ => false,
    }
  }

  /// Load the value a reference points at (LDP-0003 §3.1.4, LDP-0013 §3.1.4).
  ///
  /// A dynamic-array reference value *is* its descriptor address, so it passes
  /// through unchanged. Every other target — count-carrying `text`/`binary`
  /// descriptor copies and storage-slot targets — is loaded from the address
  /// the reference value carries, with the target's typed layout.
  fn load_reference_target(&mut self, value: ValueId, target: &IrType) -> ValueId {
    match target {
      IrType::DynamicArray { .. } => value,
      _ => {
        let address = self.reference_address(value);
        self.builder.load(address, target.clone())
      }
    }
  }

  /// Safe `value at r` read (LDP-0013 §3.1.4). A storage reference loads the
  /// current target value from the origin slot (optional tag/payload, enum
  /// active variant, lexicon descriptor words as appropriate). A count-carrying
  /// reference returns an owned snapshot copy: a deep-copied array descriptor or
  /// freshly copied `text`/`binary` bytes, registered as a statement temporary.
  fn try_generate_value_at_read(&mut self, unary: &UnaryExpr) -> CompileResult<ValueId> {
    let operand_type_str = self.lookup_expr_type(&unary.operand);
    if operand_type_str.is_empty() || operand_type_str == "unknown" {
      return Err(CompileError::Generic(
        "`value at` operand has no resolvable type".to_string(),
      ));
    }
    let Some((_readonly, target_str)) = TypeInference::strip_reference_prefix(&operand_type_str)
    else {
      return Err(CompileError::Generic(format!(
        "safe `value at` requires a reference, got '{operand_type_str}' (LDP-0012 §3.3.5)"
      )));
    };
    let kind = match reference_target_kind(&operand_type_str) {
      Some(kind) => kind,
      None => {
        return Err(CompileError::Generic(format!(
          "safe `value at` requires a reference, got '{operand_type_str}'"
        )));
      }
    };
    let target = self.type_string_to_ir_type(target_str);
    let reference_type = IrType::reference(target.clone());
    let reference =
      self.try_generate_expr_with_resolved_type(&unary.operand, Some(&reference_type))?;
    let reference_value_type = self.get_value_type(reference);
    if !matches!(reference_value_type, IrType::Reference { .. }) {
      return Err(CompileError::Generic(format!(
        "`value at` operand produced '{reference_value_type}', expected a reference"
      )));
    }
    match kind {
      ReferenceTargetKind::Storage => Ok(self.load_reference_target(reference, &target)),
      ReferenceTargetKind::CountCarrying => match &target {
        IrType::DynamicArray { .. } => {
          let copied = self.emit_dynamic_array_deep_copy(reference, &target);
          self.register_owned_temp_as(copied, target.clone());
          Ok(copied)
        }
        IrType::Struct { name } if name == "text" || name == "binary" => {
          let loaded = self.load_reference_target(reference, &target);
          let copied = self.emit_owned_value_copy(loaded, &target);
          self.register_owned_temp_as(copied, target.clone());
          Ok(copied)
        }
        other => Err(CompileError::Generic(format!(
          "unsupported count-carrying reference target '{other}' for `value at`"
        ))),
      },
    }
  }

  /// If `value` is a reference, the value a consumer should read: the target
  /// value loaded from it, or the array descriptor pointer unchanged
  /// (LDP-0003 §3.1.4).
  fn read_through_reference(&mut self, value: ValueId, ty: &IrType) -> ValueId {
    match ty {
      IrType::Reference { target } => self.load_reference_target(value, target.as_ref()),
      _ => value,
    }
  }

  /// Generate `ref to x` (LDP-0003 §3.1.4, LDP-0013 §3.1.4).
  ///
  /// - A pure static text literal points at a hidden immutable static global.
  /// - Count-carrying targets (`array`, `text`, `binary`) keep the descriptor
  ///   copy: every descriptor word is copied into a frame slot and the payload
  ///   bytes stay shared with the origin.
  /// - Storage targets (scalars, `pointer`, structs, enums, optionals, lexicons)
  ///   yield the origin storage slot address directly, with no descriptor copy.
  fn generate_ref_to(&mut self, operand: &Expr) -> CompileResult<ValueId> {
    // `ref to s.values` is the explicit spelling of the reference an `inline`
    // field read already produces, so return that view rather than copying its
    // descriptor again (LDP-0003 §3.2.3).
    if self.is_inline_field_read(operand) {
      return self.inline_field_reference(operand);
    }

    // A pure static text literal has whole-program static storage: build a
    // hidden `text` global whose bytes are materialised in static memory.
    if let Some(text) = Self::static_text_literal(operand) {
      let gid = self.add_static_ref_literal_global(&text);
      let address = self.builder.global_addr(gid);
      return Ok(
        self
          .builder
          .bitcast(address, IrType::reference(IrType::struct_ref("text"))),
      );
    }

    // A pure static raw-bytes literal has the same static storage. A single
    // byte defaults to `byte` (`ref to 0x[50]` is `readonly ref of byte`); a
    // multi-byte literal is `binary`.
    if let Some(bytes) = Self::static_binary_literal(operand) {
      if bytes.len() == 1 {
        let gid = self.add_static_byte_literal_global(bytes[0]);
        let address = self.builder.global_addr(gid);
        return Ok(
          self
            .builder
            .bitcast(address, IrType::reference(IrType::Byte)),
        );
      }
      let gid = self.add_static_binary_literal_global(&bytes);
      let address = self.builder.global_addr(gid);
      return Ok(
        self
          .builder
          .bitcast(address, IrType::reference(IrType::struct_ref("binary"))),
      );
    }

    let operand_type_str = self.lookup_expr_type(operand);
    if operand_type_str.is_empty() || operand_type_str == "unknown" {
      return Err(CompileError::Generic(
        "`ref to` operand has no resolvable type".to_string(),
      ));
    }
    if TypeInference::strip_reference_prefix(&operand_type_str).is_some() {
      return Err(CompileError::Generic(
        "a reference cannot point at another reference (LDP-0013 §3.1.4)".to_string(),
      ));
    }
    let declared = self.type_string_to_ir_type(&operand_type_str);

    // `text` / `binary`: copy the origin's descriptor into a frame slot and yield
    // that slot's address. The descriptor is taken as a *value* rather than read
    // back from the origin's address because the interpreter's memory model
    // stores a nested aggregate as one entry: a `text` field of a struct is not
    // three words at its offset, while a dedicated slot is. The bytes behind the
    // descriptor stay the origin's; nothing is copied and nothing is released
    // (LDP-0003 §3.1.4).
    if let IrType::Struct { name } = &declared
      && (name == "text" || name == "binary")
    {
      let descriptor = self.try_generate_expr(operand)?;
      let slot = self.builder.alloca(declared.clone());
      self.builder.store(descriptor, slot);
      return Ok(self.builder.bitcast(slot, IrType::reference(declared)));
    }

    if matches!(declared, IrType::DynamicArray { .. }) {
      let Some((origin, target_type)) = self.dynamic_array_storage(operand)? else {
        return Err(CompileError::Generic(
          "`ref to` requires stored array storage (LDP-0003 §3.1.4)".to_string(),
        ));
      };
      let IrType::DynamicArray { rank, .. } = &target_type else {
        return Err(CompileError::Generic(format!(
          "`ref to` requires a dynamic array, got '{target_type}'"
        )));
      };
      let fields = crate::ir::dynamic_array_descriptor_fields(*rank).ok_or_else(|| {
        CompileError::Generic(format!(
          "no dynamic-array descriptor layout for rank {rank}"
        ))
      })?;
      let descriptor_copy = self.builder.alloca(target_type.clone());
      for field in fields {
        let word_type = if field.name == "ptr" {
          IrType::raw_ptr()
        } else {
          IrType::U64
        };
        let source = self.add_descriptor_offset(origin, field.offset);
        let word = self.builder.load(source, word_type);
        let destination = self.add_descriptor_offset(descriptor_copy, field.offset);
        self.builder.store(word, destination);
      }
      // The value of a reference is the descriptor copy's address, typed as a
      // reference rather than a raw pointer so an unannotated binding infers
      // `ref of T` and every read path sees the reference type. The two are the
      // same 64-bit value, so this is a reinterpretation, not a conversion.
      let reference_type = IrType::reference(target_type.clone());
      return Ok(self.builder.bitcast(descriptor_copy, reference_type));
    }

    // Storage targets point directly at the origin storage slot. No descriptor
    // is copied: writes through the reference mutate the origin, and reads load
    // the current origin value with the target's typed layout.
    let (origin, _storage_type) = self.storage_slot_address(operand)?;
    let origin = self.ensure_raw_pointer(origin);
    let reference_type = IrType::reference(declared);
    Ok(self.builder.bitcast(origin, reference_type))
  }

  /// Generate `copy of x`: an owning deep copy from an owning value or a
  /// reference (LDP-0003 §3.1.4, LDP-0013 §3.1.4). Scalars and pointers copy by
  /// value; every owning aggregate copies through the compiled deep-copy path.
  fn generate_copy_of(&mut self, operand: &Expr) -> CompileResult<ValueId> {
    let type_str = self.lookup_expr_type(operand);
    if type_str.is_empty() || type_str == "unknown" {
      return Err(CompileError::Generic(
        "`copy of` operand has no resolvable type".to_string(),
      ));
    }
    if let Some(wrapper) = parse_reference_wrapper(&type_str)
      && wrapper.kind == ReferenceWrapperKind::View
    {
      return Err(CompileError::Generic(
        "`copy of` cannot materialise a view (LDP-0013 §3.5.4)".to_string(),
      ));
    }
    let operand_type = self.type_string_to_ir_type(&type_str);
    let target = match &operand_type {
      IrType::Reference { target } => target.as_ref().clone(),
      other => other.clone(),
    };
    if matches!(target, IrType::Void) {
      return Err(CompileError::Generic(format!(
        "`copy of` requires an owned value, got '{type_str}'"
      )));
    }
    let value = self.try_generate_expr_with_resolved_type(operand, Some(&operand_type))?;
    let source = match &operand_type {
      IrType::Reference { target } => match target.as_ref() {
        // A dynamic-array reference value is its descriptor address; the deep
        // copy loads the descriptor through the reference itself.
        IrType::DynamicArray { .. } => value,
        _ => self.load_reference_target(value, target.as_ref()),
      },
      _ => value,
    };
    let copied = match &target {
      IrType::DynamicArray { .. } => {
        let copied = self.emit_dynamic_array_deep_copy(source, &target);
        self.register_owned_temp_as(copied, target.clone());
        copied
      }
      IrType::Struct { .. } | IrType::Lexicon { .. } | IrType::Optional(_) => {
        let copied = self.emit_owned_value_copy(source, &target);
        self.register_owned_temp_as(copied, target.clone());
        copied
      }
      IrType::Array { .. } => {
        let copied = self.builder.deep_copy(source, target.clone());
        self.register_owned_temp_as(copied, target.clone());
        copied
      }
      // Scalars and pointers are already complete values; the load through a
      // reference (if any) produced an independent copy of the word(s).
      _ => source,
    };
    Ok(copied)
  }

  /// A binary-operator operand, read through a reference when it is one.
  ///
  /// Concatenation consumes — and frees — its inputs, so a `text` reference,
  /// whose bytes belong to the origin, contributes a **copy** instead of the
  /// origin's buffer. Comparison and the other operators only read, so they take
  /// the target value directly (LDP-0003 §3.1.4).
  fn binary_operand_value(&mut self, value: ValueId, op: &BinaryOp) -> ValueId {
    let reference_type = self.get_value_type(value);
    let IrType::Reference { target } = &reference_type else {
      return value;
    };
    let target_type = target.as_ref().clone();
    let read = self.read_through_reference(value, &reference_type);
    if matches!(op, BinaryOp::Append)
      && matches!(&target_type, IrType::Struct { name } if name == "text")
    {
      self.builder.copy_text(read)
    } else {
      read
    }
  }

  /// Generate code for pointer-to (&x) operation.
  ///
  /// The address is resolved through the same typed storage path `ref to`
  /// uses: variables, globals, fields, array elements, and projections through
  /// a reference all yield the address of the live storage slot.
  fn generate_pointer_to(&mut self, operand_expr: &Expr) -> ValueId {
    let (address, _storage_type) =
      Self::unwrap_or_panic(self.storage_slot_address(operand_expr), "pointer to");
    self.ensure_raw_pointer(address)
  }

  /// Generate code for value-at (*x) operation (dereference).
  fn generate_value_at(
    &mut self,
    pointer: ValueId,
    pointer_expr: &Expr,
    resolved_type: Option<&IrType>,
  ) -> ValueId {
    // Priority: caller-provided type → symbol manager's pointer tracking → error.
    let target_type = if let Some(rt) = resolved_type {
      rt.clone()
    } else if let Some(manager) = &self.symbol_manager {
      Self::resolve_value_at_type(manager, pointer_expr, self)
    } else {
      ice!("value at: no symbol manager available — invariant violation")
    };
    self.builder.load(pointer, target_type)
  }

  /// Resolve a pointer variable's pointee type from the IR scope map or the
  /// symbol database. `pointer_to_type` records the **name** of the variable the
  /// pointer was created from, not a type spelling.
  fn resolve_pointer_target_type(
    manager: &crate::semantic_analysis::SqliteSymbolManager,
    name: &str,
    ir: &IrGenerator,
  ) -> Option<IrType> {
    // The IR scope map covers every pointer local, test-case local, suite
    // global, and module global. A typed `ptr<T>` already carries the target.
    if let Some(info) = ir.lookup_var(name)
      && let IrType::Ptr(inner) = &info.var_type
      && !matches!(inner.as_ref(), IrType::Void)
    {
      return Some(inner.as_ref().clone());
    }
    // Symbol database fallback (e.g. an imported global not in the scope map).
    if let Ok(Some(symbol)) = manager.lookup_var_symbol(name)
      && let Some(target_var_name) = &symbol.pointer_to_type
    {
      if let Some(target) = ir.lookup_var(target_var_name) {
        return Some(target.var_type);
      }
      if let Ok(Some(target_symbol)) = manager.lookup_var_symbol(target_var_name) {
        return Some(ir.type_string_to_ir_type(&target_symbol.data_type));
      }
    }
    None
  }

  /// Resolve the target type for value-at when no caller-provided type is available.
  fn resolve_value_at_type(
    manager: &crate::semantic_analysis::SqliteSymbolManager,
    pointer_expr: &Expr,
    ir: &IrGenerator,
  ) -> IrType {
    // Unwrap `unsafe bitcast` wrapper: `value at (unsafe bitcast p)` — resolve p's target type
    let pointer_expr = if let Expr::Unary(un) = pointer_expr {
      if matches!(un.operator, UnaryOp::UnsafeBitcast) {
        un.operand.as_ref()
      } else {
        pointer_expr
      }
    } else {
      pointer_expr
    };

    if let Expr::Identifier(id) = pointer_expr {
      if let Some(target) = Self::resolve_pointer_target_type(manager, id.name(), ir) {
        return target;
      }
      let known = ir.lookup_var(id.name()).is_some()
        || matches!(manager.lookup_var_symbol(id.name()), Ok(Some(_)));
      if known {
        ice!(
          "value at '{}': pointer has no tracked target type",
          id.name()
        )
      }
      ice!(
        "value at: variable '{}' not found in symbol manager",
        id.name()
      )
    }
    if let Expr::MemberAccess(member) = pointer_expr {
      if let Expr::Identifier(obj) = &*member.object {
        let obj_type =
          ir.lookup_var(obj.name())
            .map(|info| info.var_type)
            .or_else(|| match manager.lookup_var_symbol(obj.name()) {
              Ok(Some(symbol)) => Some(ir.type_string_to_ir_type(&symbol.data_type)),
              Ok(None) => None,
              Err(e) => ice!("value at '{}': symbol lookup failed: {}", obj.name(), e),
            });
        if let Some(obj_type) = obj_type
          && let IrType::Struct { name } = &obj_type
          && let Some(layout) = ir.type_layouts.get(name)
          && let Some(field_idx) = layout
            .field_names
            .iter()
            .position(|f| f == &member.member.node)
        {
          let field_type = &layout.field_types[field_idx];
          if let IrType::Ptr(inner) = field_type {
            if matches!(inner.as_ref(), IrType::Void) {
              ice!(
                "value at on '{}.{}': field is a raw (Void) pointer — cannot determine target type. Use 'unsafe bitcast as T'.",
                obj.name(),
                member.member.node
              )
            }
            return inner.as_ref().clone();
          }
          ice!(
            "value at on '{}.{}': field is not a pointer type",
            obj.name(),
            member.member.node
          )
        }
      }
      ice!("value at: cannot resolve member access target type")
    }
    ice!("value at: cannot determine target type for non-identifier, non-member expression")
  }

  /// Non-panicking variant of `resolve_value_at_type`. Returns `None` when
  /// the pointer type cannot be determined (raw pointers).
  fn try_resolve_value_at_type(
    manager: &crate::semantic_analysis::SqliteSymbolManager,
    pointer_expr: &Expr,
    ir: &IrGenerator,
  ) -> Option<IrType> {
    // Unwrap `unsafe bitcast` wrapper: `value at (unsafe bitcast p)` — resolve p's target type
    let pointer_expr = if let Expr::Unary(un) = pointer_expr {
      if matches!(un.operator, UnaryOp::UnsafeBitcast) {
        un.operand.as_ref()
      } else {
        pointer_expr
      }
    } else {
      pointer_expr
    };

    if let Expr::Identifier(id) = pointer_expr {
      return Self::resolve_pointer_target_type(manager, id.name(), ir);
    }
    None
  }

  /// Get the type of an IR value by looking it up in the current function.
  /// Returns I64 as default if the type cannot be determined.
  fn get_value_type(&self, value: ValueId) -> IrType {
    // Get the current function to look up the value type
    if let Some(func_id) = self.builder.get_current_func()
      && let Some(func) = self.builder.module().function(func_id)
      && let Some(ty) = func.value_type(value)
    {
      return ty.clone();
    }
    // Default fallback type
    // NOTE: This can happen with external function calls where the value type isn't tracked
    // in the current function's table. In such cases, I64 is a reasonable default but may
    // not always be correct. A better approach would be to track return types of external calls.
    IrType::I64
  }

  /// Generate a type conversion instruction based on source and target types.
  /// This selects the appropriate conversion instruction (sext, zext, trunc, etc.)
  /// based on the actual source and target types.
  /// Lower `value as text [format ...]` (LDP-0014) into a runtime formatting
  /// call. The value is evaluated once, then the modifier operands left to
  /// right, then the value is rendered with the resulting specification.
  fn try_generate_text_conversion(&mut self, conv: &ConversionExpr) -> CompileResult<ValueId> {
    let prev_spec = self.format_spec;
    let operand = conv.operand.as_ref();
    let source_type_str = self.lookup_expr_type(operand);
    let source_ir_type = if source_type_str.is_empty() || source_type_str == "unknown" {
      None
    } else {
      Some(self.type_string_to_ir_type(&source_type_str))
    };
    let is_summary = conv.format.as_ref().is_some_and(|clause| {
      clause
        .modifiers
        .iter()
        .any(|modifier| matches!(modifier.kind, FormatModifierKind::Summary))
    });
    let effective_type = Self::effective_type_spelling(&source_type_str).to_string();

    // Lexicon and dynamic-array values resolve through their storage/receiver
    // so the value is evaluated once and its descriptor is not mistaken for a
    // raw pointer by the generic path.
    if reference_lexicon_type_parts(&source_type_str)
      .or_else(|| lexicon_type_parts(&source_type_str))
      .is_some()
    {
      let (container, value_ty) = self.generate_lexicon_receiver(operand, None)?;
      let spec = if let Some(clause) = &conv.format {
        self.format_spec_from_clause(clause)?
      } else {
        FormatSpecIr::default_spec()
      };
      self.format_spec = spec;
      if is_summary {
        self.begin_binary_format();
      }
      let key_ty = IrType::struct_ref("text");
      let text = self.format_lexicon_value(container, &key_ty, &value_ty, "", false);
      let text = self.as_text_value(text);
      if is_summary {
        self.end_binary_format();
      }
      self.format_spec = prev_spec;
      return Ok(text);
    }

    if is_array_type_str(&effective_type) {
      let storage = self.dynamic_array_storage(operand)?;
      if let Some((descriptor, storage_type)) = storage
        && let Some((element, rank)) = Self::array_view(&storage_type)
      {
        let spec = if let Some(clause) = &conv.format {
          self.format_spec_from_clause(clause)?
        } else {
          FormatSpecIr::default_spec()
        };
        self.format_spec = spec;
        if is_summary {
          self.begin_binary_format();
        }
        let text = self.format_dynamic_array_value(descriptor, element, rank);
        let text = self.as_text_value(text);
        if is_summary {
          self.end_binary_format();
        }
        self.format_spec = prev_spec;
        return Ok(text);
      }
    }

    // Evaluate the value first (before any modifier operand).
    let value = self.try_generate_expr_with_resolved_type(operand, source_ir_type.as_ref())?;

    // Evaluate modifier operands once, in source order.
    let spec = if let Some(clause) = &conv.format {
      self.format_spec_from_clause(clause)?
    } else {
      FormatSpecIr::default_spec()
    };

    self.format_spec = spec;
    if is_summary {
      self.begin_binary_format();
    }
    let value_type = self.get_value_type(value);
    let was_reference = matches!(value_type, IrType::Reference { .. });
    let rendered = self.format_value_piece(value, &value_type, "", false, false);
    let rendered = self.as_text_value(rendered);
    if is_summary {
      self.end_binary_format();
    }
    self.format_spec = prev_spec;
    // Formatting consumes the operand's value but not its storage. A fresh
    // owning result (a function return, constructor, or copy) must be released
    // once its text has been produced; a variable/field/element read is owned by
    // its place, and a reference owns nothing.
    if !was_reference
      && self.type_owns_heap_data(&value_type)
      && !self.expr_reads_stored_owning_value(operand)
      && !self.expr_borrows_dynamic_array_element(operand)
    {
      self.take_statement_temp(value);
      self.release_owned_temp(value, value_type);
    }
    Ok(rendered)
  }

  fn generate_type_conversion(
    &mut self,
    src_value: ValueId,
    source_type: IrType,
    target_type: IrType,
  ) -> ValueId {
    // Same type: no conversion needed
    if source_type == target_type {
      return src_value;
    }

    use IrType::*;

    // Helper to check if a type is signed integer
    let is_signed_int = |ty: &IrType| matches!(ty, I8 | I16 | I32 | I64);
    // Helper to check if a type is unsigned integer
    let is_unsigned_int = |ty: &IrType| matches!(ty, U8 | U16 | U32 | U64);
    // Helper to check if a type is any integer
    let is_any_int = |ty: &IrType| is_signed_int(ty) || is_unsigned_int(ty);
    // Helper to check if a type is the raw `byte` octet type
    let is_byte = |ty: &IrType| matches!(ty, Byte);
    // Helper to check if a type is floating point
    let is_float = |ty: &IrType| matches!(ty, F16 | F32 | F64);

    match (&source_type, &target_type) {
      // Integer to Integer conversions
      (s, t) if is_any_int(s) && is_any_int(t) => {
        let src_bits = Self::int_type_bits(&source_type);
        let tgt_bits = Self::int_type_bits(&target_type);

        if src_bits < tgt_bits {
          // Widening: use sext for signed sources, zext for unsigned
          if is_signed_int(&source_type) {
            self.builder.sext(src_value, target_type)
          } else {
            self.builder.zext(src_value, target_type)
          }
        } else if src_bits > tgt_bits {
          // Narrowing: truncate
          self.builder.trunc(src_value, target_type)
        } else {
          // Same width: no conversion needed (already handled above)
          src_value
        }
      }

      // Byte ↔ integer conversions. `byte` is an 8-bit octet, converted exactly
      // like an unsigned 8-bit value (identity/zero-extend/truncate).
      (s, t) if (is_byte(s) && is_any_int(t)) || (is_any_int(s) && is_byte(t)) => {
        let src_bits = if is_byte(s) {
          8
        } else {
          Self::int_type_bits(s)
        };
        let tgt_bits = if is_byte(t) {
          8
        } else {
          Self::int_type_bits(t)
        };

        if src_bits < tgt_bits {
          self.builder.zext(src_value, target_type)
        } else if src_bits > tgt_bits {
          self.builder.trunc(src_value, target_type)
        } else {
          src_value
        }
      }

      // Float to Float conversions
      (s, t) if is_float(s) && is_float(t) => {
        let src_bits = Self::float_type_bits(&source_type);
        let tgt_bits = Self::float_type_bits(&target_type);

        if tgt_bits > src_bits {
          // Widening: extend
          self.builder.fp_ext(src_value, target_type)
        } else {
          // Narrowing: truncate
          self.builder.fp_trunc(src_value, target_type)
        }
      }

      // Signed Integer to Float
      (s, t) if is_signed_int(s) && is_float(t) => self.builder.si_to_fp(src_value, target_type),

      // Unsigned Integer to Float
      (s, t) if is_unsigned_int(s) && is_float(t) => self.builder.ui_to_fp(src_value, target_type),

      // Float to Signed Integer
      (s, t) if is_float(s) && is_signed_int(t) => self.builder.fp_to_si(src_value, target_type),

      // Float to Unsigned Integer
      (s, t) if is_float(s) && is_unsigned_int(t) => self.builder.fp_to_ui(src_value, target_type),

      // Numeric → char: a Unicode code point uses the low 32 bits; reinterpret
      // the widened/truncated value as `char`.
      (s, Char) if is_signed_int(s) || is_unsigned_int(s) => {
        let src_bits = Self::int_type_bits(&source_type);
        let as_u32 = if src_bits < 32 {
          if is_signed_int(s) {
            let wide = self.builder.sext(src_value, IrType::I32);
            self.builder.bitcast(wide, IrType::U32)
          } else {
            self.builder.zext(src_value, IrType::U32)
          }
        } else if src_bits > 32 {
          self.builder.trunc(src_value, IrType::U32)
        } else {
          src_value
        };
        self.builder.bitcast(as_u32, Char)
      }

      // Wrap value in Optional: T → Optional(T) — used for `var x as T? = expr`
      (s, IrType::Optional(inner)) if s == inner.as_ref() => self.builder.some(src_value),
      // A typed pointer wraps into an optional raw pointer (or another pointer
      // target) by bitcasting the pointer address.
      (IrType::Ptr(_), IrType::Optional(inner)) if matches!(inner.as_ref(), IrType::Ptr(_)) => {
        let converted = if source_type == **inner {
          src_value
        } else {
          self.builder.bitcast(src_value, (**inner).clone())
        };
        self.builder.some(converted)
      }

      // Pointer conversions
      (Ptr(_), t) if is_any_int(t) => {
        // Pointer to integer: just pass through (bit pattern reinterpretation)
        src_value
      }

      (s, Ptr(_)) if is_unsigned_int(s) || is_signed_int(s) => {
        // Integer (signed or unsigned) to pointer: use int_to_ptr
        // Note: Negative integers will be reinterpreted as large unsigned pointers
        self.builder.int_to_ptr(src_value)
      }

      (Ptr(_), Ptr(_)) => {
        // Pointer to pointer: no conversion needed
        src_value
      }

      // A reference value is an 8-byte pointer to a descriptor copy
      // (LDP-0003 §3.1.4). `ref to` yields an address and a reference variable
      // loads one, so the two representations convert without an operation.
      (Ptr(_), Reference { .. }) | (Reference { .. }, Ptr(_)) => src_value,

      // A fixed array (`[N x T]`, an `inline` struct field) is pointer-like: the
      // address of its elements *is* the value. An array literal arrives as
      // `ptr<[N x T]>` and converts with no operation; `BuildStruct` then reads
      // the elements into the struct's value (LDP-0003 §3.2.1). Scoped to the
      // identical array type — a generic `ptr<T> -> T` would accept values this
      // model cannot represent.
      (Ptr(inner), target @ Array { .. }) if **inner == *target => src_value,

      // An enum variant value converts to its enum type. Both layouts place the
      // discriminant at offset 0 and the payload from offset 8, so the variant is
      // written at the start of an enum-sized slot and read back as the enum value;
      // the bytes past the variant stay unspecified but are never read (every read
      // goes through the active variant's layout). LDP-0003 §2.1.2.
      (Struct { name: source }, Struct { name: target })
        if self.is_enum_variant_type(source, target) =>
      {
        let slot = self.builder.alloca(target_type.clone());
        self.builder.store(src_value, slot);
        self.builder.load(slot, target_type.clone())
      }

      // Conversions that should have been caught by semantic analysis
      _ => {
        ice!(
          "Unsupported type conversion from {:?} to {:?} — semantic analysis should have rejected this",
          source_type,
          target_type
        );
      }
    }
  }

  /// True when `variant` is `<enum_name>__<variant>` for a variant of `enum_name`.
  fn is_enum_variant_type(&self, variant: &str, enum_name: &str) -> bool {
    self.enum_variants.get(enum_name).is_some_and(|variants| {
      variants
        .iter()
        .any(|(name, _)| variant == format!("{enum_name}__{name}"))
    })
  }

  /// The source spelling of an enum type named by an IR type, if it is one.
  ///
  /// Accepts both the enum itself (`Shape`) and a variant value
  /// (`Shape__Named`), because a value can pass through either representation
  /// (T-044).
  fn enum_source_type_of(&self, ty: &IrType) -> Option<String> {
    let IrType::Struct { name } = ty else {
      return None;
    };
    if self.enum_types.contains(name) {
      return Some(name.clone());
    }
    self
      .enum_types
      .iter()
      .find(|enum_name| self.is_enum_variant_type(name, enum_name))
      .cloned()
  }

  /// Get the bit width of an integer type.
  fn int_type_bits(ty: &IrType) -> usize {
    match ty {
      IrType::I8 | IrType::U8 | IrType::Byte => 8,
      IrType::I16 | IrType::U16 => 16,
      IrType::I32 | IrType::U32 => 32,
      IrType::I64 | IrType::U64 => 64,
      _ => 64, // Default
    }
  }

  /// Get the bit width of a float type.
  fn float_type_bits(ty: &IrType) -> usize {
    match ty {
      IrType::F16 => 16,
      IrType::F32 => 32,
      IrType::F64 => 64,
      _ => 64, // Default
    }
  }

  /// Generate code for an integer literal.
  /// Uses the resolved type from semantic analysis when available,
  /// otherwise defaults to i64.
  fn generate_int_literal(&mut self, lit: &IntLiteral, resolved_type: Option<&IrType>) -> ValueId {
    let ir_type = resolved_type.cloned().unwrap_or_else(|| {
      ice!(
        "IntLiteral '{}' at {}:{} generated without resolved type — \
         type must be threaded through the IR gen call chain",
        lit.value,
        lit.location.line,
        lit.location.col
      )
    });
    match &ir_type {
      IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 => {
        self.builder.const_uint(ir_type, lit.value as u64)
      }
      IrType::F16 | IrType::F32 | IrType::F64 => {
        self.builder.const_float(ir_type, lit.value as f64)
      }
      _ => self.builder.const_int(ir_type, lit.value),
    }
  }

  /// Generate code for an unsigned integer literal.
  /// Uses the resolved type from semantic analysis when available,
  /// otherwise defaults to u64.
  fn generate_uint_literal(
    &mut self,
    lit: &UintLiteral,
    resolved_type: Option<&IrType>,
  ) -> ValueId {
    let ir_type = resolved_type.cloned().unwrap_or_else(|| {
      ice!(
        "UintLiteral '{}' at {}:{} generated without resolved type — \
         type must be threaded through the IR gen call chain",
        lit.value,
        lit.location.line,
        lit.location.col
      );
    });
    self.builder.const_uint(ir_type, lit.value)
  }

  /// Generate code for a float literal.
  /// Uses the resolved type from semantic analysis when available,
  /// otherwise defaults to f64.
  /// If the target type is not a float (e.g., u32), converts via fptoui.
  fn generate_float_literal(
    &mut self,
    lit: &FloatLiteral,
    resolved_type: Option<&IrType>,
  ) -> ValueId {
    let ir_type = resolved_type.cloned().unwrap_or_else(|| {
      ice!(
        "FloatLiteral '{}' at {}:{} generated without resolved type — \
         type must be threaded through the IR gen call chain",
        lit.value,
        lit.location.line,
        lit.location.col
      );
    });
    match &ir_type {
      IrType::F16 | IrType::F32 | IrType::F64 => self.builder.const_float(ir_type, lit.value),
      _ => {
        // Non-float target type (e.g., u32 with step 0.5):
        // generate as f64 then convert to the target type
        let float_val = self.builder.const_float(IrType::F64, lit.value);
        self.generate_type_conversion(float_val, IrType::F64, ir_type)
      }
    }
  }

  /// Generate code for a hex literal.
  /// Uses the resolved type from semantic analysis. A `byte` target produces a
  /// raw-octet constant so that `var b as byte = 0x50` works.
  fn generate_hex_literal(&mut self, lit: &HexLiteral, resolved_type: Option<&IrType>) -> ValueId {
    // Parse the hex string (e.g., "0xFF" -> 255)
    let value = match u64::from_str_radix(
      lit.value.trim_start_matches("0x").trim_start_matches("0X"),
      16,
    ) {
      Ok(v) => v,
      Err(_) => {
        ice!(
          "Failed to parse hex literal '{}' as u64 — parser should have validated this",
          lit.value
        );
      }
    };
    let ir_type = match resolved_type {
      Some(t) => t.clone(),
      None => ice!(
        "HexLiteral '{}' at {}:{} generated without resolved type — \
         type must be threaded through the IR gen call chain",
        lit.value,
        lit.location.line,
        lit.location.col
      ),
    };
    match &ir_type {
      IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 | IrType::Byte => {
        self.builder.const_uint(ir_type, value)
      }
      IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64 => {
        self.builder.const_int(ir_type, value as i64)
      }
      IrType::F16 | IrType::F32 | IrType::F64 => self.builder.const_float(ir_type, value as f64),
      _ => {
        ice!(
          "Hex literal '{}' cannot be generated as type {:?}",
          lit.value,
          ir_type
        );
      }
    }
  }

  /// Generate code for a raw-bytes literal (`0x[...]`).
  ///
  /// A single byte is the `byte` literal `0x[50]` unless the expected type is
  /// `binary`, in which case it is a one-byte binary. Multi-byte literals are
  /// always `binary`. Literal bytes live in static storage via a hidden global,
  /// matching the documented static-storage rule for pure binary literals.
  fn generate_binary_literal(
    &mut self,
    lit: &BinaryLiteral,
    type_hint: Option<&IrType>,
  ) -> ValueId {
    if lit.bytes.len() == 1 {
      let expects_binary = match type_hint {
        Some(IrType::Struct { name }) if name == "binary" => true,
        Some(IrType::Optional(inner)) => {
          matches!(inner.as_ref(), IrType::Struct { name } if name == "binary")
        }
        Some(IrType::Reference { target }) => {
          matches!(target.as_ref(), IrType::Struct { name } if name == "binary")
        }
        _ => false,
      };
      if !expects_binary {
        return self.builder.const_uint(IrType::Byte, lit.bytes[0] as u64);
      }
    }
    let gid = self.add_static_binary_literal_global(&lit.bytes);
    let address = self.builder.global_addr(gid);
    self.builder.load(address, IrType::struct_ref("binary"))
  }

  /// Generate code for a character literal.
  fn generate_char_literal(&mut self, lit: &CharLiteral) -> ValueId {
    // Characters are represented as 32-bit Unicode scalar values.
    self.builder.const_uint(IrType::Char, lit.value as u64)
  }

  /// Generate code for a boolean literal.
  fn generate_bool_literal(&mut self, lit: &BoolLiteral) -> ValueId {
    self.builder.const_bool(lit.value)
  }

  /// True when an embedded `str` expression yields a value whose backing data
  /// is owned elsewhere (a variable, struct field, or array element), so that
  /// string concatenation must operate on a copy rather than the shared original.
  fn expr_borrows_text_data(&self, expr: &Expr) -> bool {
    Self::expr_is_owned_place(expr)
  }

  /// True when an expression denotes a *place* whose heap data is owned by
  /// something other than the expression itself: a variable, a struct field, or
  /// an array element.
  ///
  /// Such a value may not be handed to a consumer that frees it (string
  /// concatenation, a returned slot, a variable binding) without copying first,
  /// because the owner keeps its buffers (LDP-0003 §3.1.2).
  fn expr_is_owned_place(expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(_) | Expr::MemberAccess(_) | Expr::ArrayIndex(_) => true,
      Expr::Grouped(inner) => Self::expr_is_owned_place(inner),
      _ => false,
    }
  }

  /// True when an expression reads an owning value **out of stored storage**
  /// rather than producing a fresh one: a variable, a field, an element, `value
  /// of` such a place, or a safe `value at r` whose reference target is a
  /// storage slot (LDP-0013 §3.1.4).
  ///
  /// A binding from such a read must deep-copy, because the storage keeps the
  /// buffer (LDP-0003 §3.1.1). A count-carrying `value at r` instead returns an
  /// owned snapshot copy, already registered as a statement temporary.
  fn expr_reads_stored_owning_value(&self, expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(_) | Expr::MemberAccess(_) | Expr::ArrayIndex(_) => true,
      Expr::Grouped(inner) => self.expr_reads_stored_owning_value(inner),
      Expr::Unary(un) if matches!(un.operator, UnaryOp::ValueOf) => {
        self.expr_reads_stored_owning_value(&un.operand)
      }
      Expr::Unary(un) if matches!(un.operator, UnaryOp::ValueAt) => {
        let operand_type = self.lookup_expr_type(&un.operand);
        reference_target_kind(&operand_type) == Some(ReferenceTargetKind::Storage)
      }
      _ => false,
    }
  }

  /// True when an expression designates a struct value whose fields are stored
  /// **at real addresses**: a variable, a field of such a value, or an element
  /// of a stored array.
  ///
  /// A struct-typed field is flattened at its ABI offset (its own fields follow
  /// the same rule), so `o.inner.values` addresses the inline bytes. An rvalue
  /// (`make().values`) has no address.
  fn is_addressable_struct_object(expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(_) => true,
      Expr::MemberAccess(member) => Self::is_addressable_struct_object(&member.object),
      Expr::ArrayIndex(index) => Self::is_addressable_struct_object(&index.array),
      Expr::Grouped(inner) => Self::is_addressable_struct_object(inner),
      _ => false,
    }
  }

  /// Deep-copy an optional value: copy the payload when it is present and
  /// rebuild the optional around the copy (LDP-0003 §3.1.1).
  ///
  /// The payload copy receives the enclosing partial-copy frames, so an
  /// allocation failure inside it releases everything already built
  /// (LDP-0003 Annex B).
  fn emit_optional_deep_copy_guarded(
    &mut self,
    value: ValueId,
    inner: &IrType,
    cleanup: &[CopyCleanup],
  ) -> ValueId {
    let optional_type = IrType::optional(inner.clone());
    let struct_name = self.ensure_optional_struct(inner);
    let present = self
      .builder
      .extract_field(value, &struct_name, 0, IrType::Bool);
    let payload = self
      .builder
      .extract_field(value, &struct_name, 1, inner.clone());

    let slot = self.builder.alloca(optional_type.clone());
    let copy_block = self.builder.create_block("optional.copy");
    let none_block = self.builder.create_block("optional.none");
    let merge = self.builder.create_block("optional.merge");
    self.builder.cond_br(present, copy_block, none_block);

    self.builder.position_at(copy_block);
    let copied = self.emit_owned_value_copy_guarded(payload, inner, cleanup);
    let some = self.builder.some(copied);
    self.builder.store(some, slot);
    self.builder.br(merge);

    self.builder.position_at(none_block);
    let none = self.build_optional_none(inner);
    self.builder.store(none, slot);
    self.builder.br(merge);

    self.builder.position_at(merge);
    self.builder.load(slot, optional_type)
  }

  /// Whether a `return` expression moves a local's heap buffers to the caller
  /// instead of copying them (LDP-0003 §3.1.2).
  ///
  /// Only a plain identifier bound to a local that owns heap data moves: a
  /// parameter is caller-owned and a global is never moved-from, so neither is
  /// a move source, and a field or element is owned by its container.
  fn return_moves_local(&self, expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(id) if id.path.len() == 1 => match self.lookup_var(id.name()) {
        Some(info) => {
          info.global_id.is_none()
            && self.type_owns_heap_data(&info.var_type)
            && !self.borrowed_bindings.contains(&info.allocation)
        }
        None => false,
      },
      Expr::Grouped(inner) => self.return_moves_local(inner),
      _ => false,
    }
  }

  /// True when evaluating `expr` yields a value whose heap data is owned by a
  /// dynamic array's payload, so a consumer that takes ownership must deep-copy
  /// it first (LDP-0003 §3.1.1).
  ///
  /// Indexing a dynamic array returns the element *value*: for an owning element
  /// type (`text`, a struct with an owning field, an owning optional) that value
  /// still points at the array's buffer, which the array destroys. Binding it to
  /// a variable, storing it in another slot, or returning it therefore copies
  /// it. Only an element type that owns heap data can borrow — a scalar-only
  /// element is a complete value in its words.
  fn expr_borrows_dynamic_array_element(&self, expr: &Expr) -> bool {
    match expr {
      Expr::ArrayIndex(index) => match self.dynamic_array_operand_type(&index.array) {
        Some(IrType::DynamicArray { element, .. }) => self.type_owns_heap_data(&element),
        _ => false,
      },
      // A field of a borrowed element (and of a borrowed element's field) is
      // borrowed as well.
      Expr::MemberAccess(member) => self.expr_borrows_dynamic_array_element(&member.object),
      Expr::Grouped(inner) => self.expr_borrows_dynamic_array_element(inner),
      _ => false,
    }
  }

  /// Generate code for a string literal.
  fn generate_string_literal(&mut self, lit: &StringLiteral) -> ValueId {
    let saved_spec = self.format_spec;
    self.format_spec = FormatSpecIr::default_spec();
    self.begin_binary_format();
    let result = self.generate_string_literal_inner(lit);
    self.end_binary_format();
    self.format_spec = saved_spec;
    result
  }

  fn generate_string_literal_inner(&mut self, lit: &StringLiteral) -> ValueId {
    // Handle string embedded values by concatenating text and embedded expressions
    let mut parts_values = Vec::new();

    for part in &lit.parts {
      match part {
        crate::ast::definitions::StringPart::Text(text) => {
          parts_values.push(self.builder.const_string(&text.node));
        }
        crate::ast::definitions::StringPart::EmbeddedValue(expr) => {
          let type_str = self.lookup_expr_type(expr);
          let resolved = if type_str.is_empty() || type_str == "unknown" {
            None
          } else {
            Some(self.type_string_to_ir_type(&type_str))
          };

          // A lexicon embedded in text uses the same non-JSON shape as `write`
          // (T-059, LDP-0005 §3.7).
          if reference_lexicon_type_parts(&type_str)
            .or_else(|| lexicon_type_parts(&type_str))
            .is_some()
          {
            let (container, value_ty) = Self::unwrap_or_panic(
              self.generate_lexicon_receiver(expr, None),
              "lexicon embedded receiver",
            );
            let key_ty = IrType::struct_ref("text");
            let unit = self
              .lookup_expr_unit(expr)
              .map(|u| Self::bare_unit_text(&u))
              .unwrap_or_default();
            let lex_str = self.format_lexicon_value(container, &key_ty, &value_ty, &unit, false);
            parts_values.push(self.as_text_value(lex_str));
            continue;
          }

          // A dynamic array is rendered from its descriptor's storage: extents
          // are runtime facts, so formatting runs a real loop (§3.4). Resolve
          // the storage before generating a value, so an rvalue is evaluated
          // exactly once and a field read is not mistaken for an address.
          if let Some((element, rank)) = resolved.as_ref().and_then(Self::array_view) {
            let descriptor = Self::unwrap_or_panic(
              self.dynamic_array_storage(expr),
              "resolving dynamic-array storage for an embedded value",
            )
            .map(|(address, _)| address);
            let descriptor = match descriptor {
              Some(address) => address,
              None => ice!("an embedded array value has no storage to render"),
            };
            let array_str = self.format_dynamic_array_value(descriptor, element, rank);
            parts_values.push(array_str);
            continue;
          }

          let mut value = self.generate_expr_with_resolved_type(expr, resolved.as_ref());
          let mut value_type = self.get_value_type(value);

          // A reference embedded in text is read through. A reference to
          // `text` keeps a copied buffer because concatenation consumes its
          // input; any other target is loaded as its target value so the
          // formatting path sees the target's type (LDP-0013 §3.1.4).
          if let IrType::Reference { target } = &value_type {
            if matches!(target.as_ref(), IrType::Struct { name } if name == "text") {
              let loaded = self.load_reference_target(value, target.as_ref());
              parts_values.push(self.builder.copy_text(loaded));
              continue;
            }
            value = self.load_reference_target(value, target.as_ref());
            value_type = target.as_ref().clone();
          }

          if let IrType::Struct { name } = &value_type
            && self.enum_types.contains(name)
          {
            let enum_type = value_type.clone();
            let enum_alloc = self.builder.alloca(enum_type);
            self.builder.store(value, enum_alloc);
            // The same representation `debug` uses (`Variant(args)`), not just the
            // variant name: an embedded value stands for the whole value, and the
            // name alone drops the payload (T-022).
            let dispatch_name = format!("__lale_enum_fmt_{}", name);
            let dispatch_result = self.enum_format_call(&dispatch_name, enum_alloc);
            parts_values.push(dispatch_result);
            continue;
          }

          // Arrays are represented as a pointer to their backing data. Format
          // them as a bracketed, comma-separated list of elements (e.g.
          // `[1, 2, 3]`) instead of falling through to the `Ptr` arm below,
          // which would treat the array pointer as a text pointer.
          if let Some(array_type @ IrType::Array { .. }) = resolved.as_ref() {
            let array_str = self.format_array_value(value, array_type);
            parts_values.push(array_str);
            continue;
          }

          // A dynamic array's value is its descriptor address; its extents are
          // runtime facts, so it is formatted by a runtime loop (§3.4).

          let text_value = match &value_type {
            IrType::Struct { name } if name == "text" => {
              // A text value copied off a statement temporary is owned by this
              // statement; concatenation consumes it directly. A text value
              // whose backing data is owned elsewhere (variable, struct field,
              // array element) must be deep-copied so `concat` frees the copy
              // instead of the shared original. Temporary str values (fn
              // results, literals, conversions) own their data and are consumed
              // directly by `concat`.
              if self.is_statement_temp(value) {
                self.take_statement_temp(value);
                value
              } else if self.expr_borrows_text_data(expr.as_ref()) {
                self.builder.copy_text(value)
              } else {
                value
              }
            }
            IrType::Ptr(inner) if matches!(inner.as_ref(), IrType::Struct { name } if name == "text") =>
            {
              let loaded = self.builder.load(value, IrType::struct_ref("text"));
              self.builder.copy_text(loaded)
            }
            IrType::Ptr(_) => self.call_format_pointer(value),
            _ => self.value_to_text_ptr(value, &value_type, false),
          };
          parts_values.push(text_value);
        }
      }
    }

    if parts_values.is_empty() {
      return self.builder.const_string("");
    }

    if parts_values.len() == 1 {
      #[allow(clippy::unwrap_used)] // Invariant: len() == 1 guarantees next() returns Some
      return parts_values.into_iter().next().unwrap();
    }

    // Concatenate left-to-right
    let mut result = parts_values[0];
    for part in &parts_values[1..] {
      result = self.builder.concat(result, *part);
    }
    result
  }

  /// True when `name` is the **simple** name of an enum variant constructor
  /// (`Named` for `Shape__Named`). Such a call constructs a compound value and
  /// follows the constructor ownership rules.
  fn is_variant_constructor_name(&self, name: &str) -> bool {
    self
      .enum_variants
      .values()
      .any(|variants| variants.iter().any(|(variant, _)| variant == name))
  }

  /// Settle the ownership of one argument to a type constructor.
  ///
  /// A constructor builds its result directly from the values it receives, so an
  /// owning argument is **moved** into the constructed value rather than copied.
  /// That is sound for an rvalue (a literal, a call result): the new value takes
  /// over buffers nothing else refers to. It is not sound for a **place** (a
  /// variable, a field, an element), which keeps its own buffers; moving would
  /// leave the constructed value and the place sharing one allocation that both
  /// later release (LDP-0003 §3.1.1). A place is therefore copied, exactly as a
  /// by-value parameter passed from a place is copied.
  fn move_into_constructor(
    &mut self,
    value: ValueId,
    arg: &Expr,
    cleanup: &[CopyCleanup],
  ) -> ValueId {
    if !Self::expr_is_owned_place(arg) {
      self.take_statement_temp(value);
      return value;
    }
    let ty = self.get_value_type(value);
    if self.type_owns_heap_data(&ty) {
      let mut frames = self.copy_frames.clone();
      frames.extend_from_slice(cleanup);
      self.emit_owned_value_copy_guarded(value, &ty, &frames)
    } else {
      value
    }
  }

  /// Lower call arguments with ownership semantics (shared by direct and
  /// indirect calls, T-007/T-023).
  fn lower_call_arguments(
    &mut self,
    arguments: &[Expr],
    pre_param_types: Option<&[IrType]>,
    moves_arguments: bool,
  ) -> Vec<ValueId> {
    let mut arg_values = Vec::new();
    // A constructor copies each owning place-argument, so a failure while
    // copying a later argument must release the copies already made
    // (LDP-0003 Annex B). Moved rvalues are the caller's temporaries and stay
    // out of the chain.
    let mut argument_frames: Vec<CopyCleanup> = Vec::new();
    for (i, arg) in arguments.iter().enumerate() {
      let resolved = pre_param_types.and_then(|pts| pts.get(i));
      if let Some(IrType::Optional(inner)) = resolved
        && matches!(inner.as_ref(), IrType::DynamicArray { .. })
      {
        let optional_type = IrType::Optional(inner.clone());
        let value = Self::unwrap_or_panic(
          self.build_optional_dynamic_array_value(&optional_type, inner, arg),
          "optional-array argument",
        );
        self.take_statement_temp(value);
        arg_values.push(value);
      } else if let Some(
        lex_type @ IrType::Lexicon {
          value: lex_value_ty,
          ..
        },
      ) = resolved
      {
        let arg_value = self.generate_expr_with_resolved_type(arg, Some(lex_type));
        let owned = if Self::expr_is_lexicon_place(arg) {
          let container = self.lexicon_container_pointer(arg_value, lex_type);
          self
            .builder
            .lexicon_copy(container, (**lex_value_ty).clone())
        } else {
          self.take_statement_temp(arg_value);
          if matches!(self.get_value_type(arg_value), IrType::Ptr(_)) {
            self.builder.load(arg_value, lex_type.clone())
          } else {
            arg_value
          }
        };
        arg_values.push(owned);
      } else if let Some(IrType::Reference { target }) = resolved
        && matches!(target.as_ref(), IrType::Struct { name } if name == "text")
        && Self::static_text_literal(arg).is_some()
      {
        let value = Self::unwrap_or_panic(self.generate_ref_to(arg), "literal reference argument");
        arg_values.push(value);
      } else if let Some(IrType::Reference { target }) = resolved
        && Self::static_binary_literal(arg).is_some()
        && (matches!(target.as_ref(), IrType::Struct { name } if name == "binary")
          || matches!(target.as_ref(), IrType::Byte))
      {
        let value = Self::unwrap_or_panic(
          self.generate_static_binary_reference(arg, target.as_ref()),
          "binary literal reference argument",
        );
        arg_values.push(value);
      } else if let Some(dynamic_type @ IrType::DynamicArray { .. }) = resolved {
        let arg_value = self.generate_expr_with_resolved_type(arg, resolved);
        let arg_value = if matches!(self.get_value_type(arg_value), IrType::Ptr(_)) {
          self.builder.load(arg_value, dynamic_type.clone())
        } else {
          arg_value
        };
        let arg_value = if self.is_dynamic_array_lvalue(arg) {
          self.emit_dynamic_array_deep_copy(arg_value, dynamic_type)
        } else {
          self.take_statement_temp(arg_value);
          arg_value
        };
        arg_values.push(arg_value);
      } else {
        let value = self.generate_expr_with_resolved_type(arg, resolved);
        let value = if moves_arguments {
          let owned_place = Self::expr_is_owned_place(arg);
          let ty = self.get_value_type(value);
          let value = self.move_into_constructor(value, arg, &argument_frames);
          if owned_place && self.type_owns_heap_data(&ty) {
            argument_frames.push(CopyCleanup::Value { value, ty });
          }
          value
        } else {
          value
        };
        arg_values.push(value);
      }
    }
    arg_values
  }

  /// Convert call arguments to the declared parameter types (shared by direct
  /// and indirect calls).
  fn coerce_call_arguments(
    &mut self,
    arg_values: Vec<ValueId>,
    param_types: Option<&[IrType]>,
  ) -> Vec<ValueId> {
    if let Some(param_types) = param_types {
      arg_values
        .into_iter()
        .zip(param_types)
        .map(|(arg, param_ty)| {
          let arg_type = self.get_value_type(arg);
          if arg_type != *param_ty {
            if let (IrType::Struct { .. }, IrType::Ptr(inner)) = (&arg_type, param_ty)
              && let IrType::Struct { .. } = inner.as_ref()
            {
              let tmp = self.builder.alloca(arg_type.clone());
              self.builder.store(arg, tmp);
              return tmp;
            }
            self.generate_type_conversion(arg, arg_type, param_ty.clone())
          } else {
            arg
          }
        })
        .collect()
    } else {
      arg_values
    }
  }

  /// Generate code for an indirect call `call cb(args)` (T-023).
  fn generate_indirect_call_expr(
    &mut self,
    call: &crate::ast::IndirectCall,
    _resolved_type: Option<&IrType>,
  ) -> ValueId {
    let func_value = self.generate_expr(&call.target);
    let fn_ty = self.get_value_type(func_value);
    let (params, ret) = match fn_ty {
      IrType::Fn { params, ret } => (params, *ret),
      other => {
        return Self::unwrap_or_panic(
          Err(format!("`call` target is not a function pointer (got '{other}')").into()),
          "indirect call",
        );
      }
    };
    let arg_values = self.lower_call_arguments(&call.arguments, Some(&params), false);
    let final_args = self.coerce_call_arguments(arg_values, Some(&params));
    self.builder.call_indirect_at(
      func_value,
      final_args,
      ret,
      &call.location.source_file,
      call.location.line as i64,
      call.location.col as i64,
    )
  }

  /// Generate code for a function call.
  fn generate_fn_call_expr(&mut self, fn_call: &FnCall, resolved_type: Option<&IrType>) -> ValueId {
    // Enum-variant access (`Shape.Point`) and module-qualified access
    // (`math.double`) both use the *last* path segment: the function is
    // registered in the symbol database by its simple name.
    let fn_name = if fn_call.target.node.len() > 1 {
      fn_call.target.node.last().cloned().unwrap_or_default()
    } else {
      fn_call.target.node.join(".")
    };
    // Resolve suite-qualified function names so calls to suite helpers emit a
    // call to the mangled function the analyzer registered.
    let fn_name = self.resolve_suite_fn_name(&fn_name);

    // `abs` is the built-in numeric absolute value when no user or imported
    // function shadows it (T-006). A signed minimum traps.
    if fn_name == "abs" && self.is_builtin_abs() {
      let value = match fn_call.arguments.first() {
        Some(argument) => self.generate_expr_with_resolved_type(argument, resolved_type),
        None => {
          return Self::unwrap_or_panic(
            Err("abs expects 1 numeric argument but got 0".into()),
            "`abs`",
          );
        }
      };
      let ty = self.get_value_type(value);
      let supported = matches!(
        ty,
        IrType::I8
          | IrType::I16
          | IrType::I32
          | IrType::I64
          | IrType::U8
          | IrType::U16
          | IrType::U32
          | IrType::U64
          | IrType::F16
          | IrType::F32
          | IrType::F64
      );
      if !supported {
        return Self::unwrap_or_panic(
          Err(format!("abs requires a numeric scalar, got '{:?}'", ty).into()),
          "`abs`",
        );
      }
      return self.builder.abs(
        value,
        ty,
        fn_call.location.source_file.as_str(),
        fn_call.location.line as i64,
        fn_call.location.col as i64,
      );
    }

    // `transpose` is a built-in array operation with no function symbol.
    if fn_name == "transpose" {
      return Self::unwrap_or_panic(self.try_generate_array_transpose(fn_call), "`transpose`");
    }

    // `determinant` / `inverse` are built-in matrix operations with no function
    // symbol (LDP-0003 §3.7).
    if fn_name == "determinant" {
      return Self::unwrap_or_panic(
        self.try_generate_array_determinant(fn_call),
        "`determinant`",
      );
    }
    if fn_name == "inverse" {
      return Self::unwrap_or_panic(self.try_generate_array_inverse(fn_call), "`inverse`");
    }

    // The overload semantic analysis chose for this call site, when one was
    // recorded (T-007). This carries the exact full-signature name, parameter
    // types, and return type.
    let recorded_record: Option<crate::semantic_analysis::FunctionRecord> =
      self.symbol_manager.and_then(|manager| {
        manager
          .call_resolution(&fn_call.location)
          .and_then(
            |qualified| match manager.lookup_function_record(&qualified) {
              Ok(record) => record,
              Err(e) => ice!("lookup_function_record('{}') failed: {}", qualified, e),
            },
          )
      });

    // Pre-lookup: try to find parameter types before generating arguments,
    // so that literal arguments get the correct resolved type.
    // Priority: recorded overload → symbol_manager → resolved_type struct →
    // fn_name type constructor
    let pre_param_types: Option<Vec<IrType>> = recorded_record
      .as_ref()
      .map(|record| {
        record
          .parameters
          .iter()
          .map(|p| self.type_name_to_ir_type(&p.type_annotation))
          .collect()
      })
      .or_else(|| {
        self.symbol_manager.and_then(|sm| {
          sm.lookup_function(&fn_name).map(|fi| {
            fi.parameters
              .iter()
              .map(|p| self.type_name_to_ir_type(&p.type_annotation))
              .collect()
          })
        })
      })
      .or_else(|| {
        resolved_type.and_then(|rt| match rt {
          IrType::Struct { name } => self
            .type_layouts
            .get(name)
            .map(|layout| layout.field_types.clone()),
          _ => None,
        })
      })
      .or_else(|| {
        self
          .type_layouts
          .get(&fn_name)
          .map(|layout| layout.field_types.clone())
      });

    // Generate code for each argument, with type context if available.
    // By-value array parameters take an owned descriptor value; reference
    // arguments are `ref to x` expressions whose value is already a reference.
    //
    // A type constructor builds its result directly from the incoming field
    // values rather than deep-copying them, so an owning argument is moved into
    // the constructed value. An enum variant constructor is one too, but it is
    // named by the variant (`Named`), while its layout is keyed by the variant
    // type (`Shape__Named`).
    let moves_arguments =
      self.type_layouts.contains_key(&fn_name) || self.is_variant_constructor_name(&fn_name);
    let arg_values = self.lower_call_arguments(
      &fn_call.arguments,
      pre_param_types.as_deref(),
      moves_arguments,
    );

    // Build qualified function name using available semantic context.
    // Priority: recorded overload → argument-type resolver → symbol_manager.
    let qualified_fn_name = if let Some(record) = &recorded_record {
      Self::call_target_name(&fn_name, record)
    } else if let Some(manager) = self.symbol_manager {
      let multiple = manager
        .lookup_functions_by_simple_name(&fn_name)
        .map(|records| records.len() > 1)
        .unwrap_or(false);
      if multiple
        && let Some(qualified_name) = self.find_qualified_function_by_args(&fn_name, &arg_values)
      {
        qualified_name
      } else if let Ok(Some((qualified_name, linkage))) =
        manager.lookup_function_qualified_name_and_linkage(&fn_name)
      {
        // The database has the authoritative qualified name
        let linkage = linkage.to_lowercase();
        // An imported C symbol and a C-ABI export are both addressed by their
        // plain names in the IR: the export's DB key stays mangled because it
        // also scopes the function's parameters (LDP-0003 §3.3).
        if (linkage == "import" || linkage == "export_c") && !fn_name.starts_with("__lale_") {
          // Imported C function - use simple name, because C does not support function overloading
          // Exception: __lale_ prefixed functions are Lale stdlib stubs that use qualified names
          fn_name.clone()
        } else {
          // User-defined or stdlib function - use qualified name from database
          qualified_name
        }
      } else if let Some(qualified_name) =
        self.find_qualified_function_by_args(&fn_name, &arg_values)
      {
        qualified_name
      } else {
        // Not in symbol database — may be a type constructor or compiler-internal
        // function. These are resolved downstream from type_layouts or the IR module.
        fn_name.clone()
      }
    } else {
      // No semantic context — type constructors, externs, or builtins
      fn_name.clone()
    };

    // Look up the function to get its return type and parameter types
    // Use the qualified name that we built - if not found, try other semantic sources
    let (return_type, param_types) = if let Some(func) =
      self.builder.module().function_by_name(&qualified_fn_name)
    {
      let param_types = func.params.iter().map(|p| p.ty.clone()).collect::<Vec<_>>();
      (func.return_type.clone(), Some(param_types))
    } else if let Some(record) = &recorded_record {
      let return_type = self.type_string_to_ir_type(&record.return_type);
      let param_types = Some(
        record
          .parameters
          .iter()
          .map(|p| self.type_name_to_ir_type(&p.type_annotation))
          .collect(),
      );
      (return_type, param_types)
    } else {
      // Qualified name not in module - try symbol manager
      if let Some(manager) = self.symbol_manager {
        // Use symbol manager for function lookup
        let global_table = manager.get_symbol_table(crate::semantic_analysis::VarScope::Global);
        if let Some(symbol) = global_table.get(&fn_name) {
          let return_type = self.type_string_to_ir_type(&symbol.data_type);
          (return_type, None)
        } else if fn_name == "text" && fn_call.arguments.len() == 3 {
          // Special case: text(ptr, bytes, chars) constructor - return text struct
          (IrType::struct_ref("text"), None)
        } else if fn_name == "binary" && fn_call.arguments.len() == 2 {
          // Special case: binary(ptr, bytes) constructor - return binary struct
          (IrType::struct_ref("binary"), None)
        } else if fn_name == "__lale_timestamp" {
          // Runtime timestamp hook — an extern returning a text (declared in builtins).
          (IrType::struct_ref("text"), None)
        } else if fn_name == "__lale_log_level" {
          // Runtime log-level hook — an extern returning an i32 (declared in builtins).
          (IrType::I32, None)
        } else {
          ice!(
            "Function '{}' at {}:{} not found in symbol table or IR module — semantic analysis incomplete",
            fn_name,
            fn_call.location.line,
            fn_call.location.col
          );
        }
      } else {
        ice!(
          "Cannot perform IR generation without symbol manager. Function '{}' cannot be verified.",
          fn_name
        );
      }
    };

    // Convert arguments to match parameter types if needed
    let final_args = self.coerce_call_arguments(arg_values, param_types.as_deref());

    // Special handling for text(ptr, bytes, chars) constructor
    if fn_name == "text" && fn_call.arguments.len() == 3 {
      // text(ptr, bytes, chars) constructor - build the struct directly
      // First argument is pointer, second is byte count (u64), third is char count (u64)
      if final_args.len() == 3 {
        let ptr_val = final_args[0];
        let bytes_val = final_args[1];
        let chars_val = final_args[2];

        // Create the text struct directly
        let text_struct = self
          .builder
          .build_struct_value("text", vec![ptr_val, bytes_val, chars_val]);
        return text_struct;
      }
    }

    // Special handling for binary(ptr, bytes) constructor
    if fn_name == "binary" && fn_call.arguments.len() == 2 {
      // binary(ptr, bytes) constructor - build the struct directly
      // First argument is pointer, second is byte count (u64).
      if final_args.len() == 2 {
        let ptr_val = final_args[0];
        let bytes_val = final_args[1];
        let binary_struct = self
          .builder
          .build_struct_value("binary", vec![ptr_val, bytes_val]);
        return binary_struct;
      }
    }

    // A contracted import (LDP-0003 §3.3.2) returns a bare C pointer. The Lale
    // value is built here from that pointer and the extent arguments the
    // declaration binds, so no marshalling layer exists at the boundary.
    if let Some(contract) = self
      .builder
      .module()
      .extern_func(&qualified_fn_name)
      .and_then(|extern_func| extern_func.ffi_return.clone())
    {
      let raw_pointer = self.builder.call_named_at(
        &qualified_fn_name,
        final_args.clone(),
        IrType::raw_ptr(),
        &fn_call.location.source_file,
        fn_call.location.line as i64,
        fn_call.location.col as i64,
      );
      return Self::unwrap_or_panic(
        self.materialize_ffi_return(
          &contract,
          raw_pointer,
          &final_args,
          &return_type,
          &fn_call.location,
        ),
        "FFI return",
      );
    }

    // Emit the function call using qualified name
    // Always use the qualified name if it was successfully built from semantic context
    // (even if not yet in module - it will be there after stdlib is loaded)
    if qualified_fn_name != fn_name {
      // We have a qualified name from semantic analysis - use it
      // This is important for stdlib functions that are loaded after main IR generation
      self.builder.call_named_at(
        &qualified_fn_name,
        final_args,
        return_type,
        &fn_call.location.source_file,
        fn_call.location.line as i64,
        fn_call.location.col as i64,
      )
    } else if self
      .builder
      .module()
      .function_by_name(&qualified_fn_name)
      .is_some()
    {
      // Qualified name matches function in module
      self.builder.call_named_at(
        &qualified_fn_name,
        final_args,
        return_type,
        &fn_call.location.source_file,
        fn_call.location.line as i64,
        fn_call.location.col as i64,
      )
    } else {
      // No qualified name available - use unqualified
      self.builder.call_named_at(
        &fn_name,
        final_args,
        return_type,
        &fn_call.location.source_file,
        fn_call.location.line as i64,
        fn_call.location.col as i64,
      )
    }
  }

  /// Build the Lale value a contracted foreign call returns (LDP-0003 §3.3.2).
  ///
  /// The foreign symbol produced `raw`, a bare pointer. The declaration says how
  /// to interpret it: `ref` / `readonly ref` wraps the buffer non-owningly,
  /// `copy` deep-copies it into Lale-owned storage. The extent words are the
  /// runtime values of the call arguments the declaration names (`of n
  /// elements`, `of n bytes`, `of n chars`).
  fn materialize_ffi_return(
    &mut self,
    contract: &FfiReturnSpec,
    raw: ValueId,
    args: &[ValueId],
    declared_type: &IrType,
    location: &SourceLocation,
  ) -> CompileResult<ValueId> {
    let bound_argument = |index: u32, what: &str| -> CompileResult<ValueId> {
      args.get(index as usize).copied().ok_or_else(|| {
        CompileError::Generic(format!(
          "FFI return binds {what} to parameter {index}, but the call has {} argument(s)",
          args.len()
        ))
      })
    };

    match &contract.shape {
      FfiReturnShape::Array { rank, extents } => {
        let (element, declared_rank) =
          declared_type
            .dynamic_array_element_and_rank()
            .ok_or_else(|| {
              CompileError::Generic(format!(
                "an FFI array return must produce an array value, got '{declared_type}'"
              ))
            })?;
        if declared_rank != *rank {
          ice!(
            "FFI return contract declares rank {rank} but the call's type '{declared_type}' \
             has rank {declared_rank}"
          );
        }
        let array_type = IrType::dynamic_array(element.clone(), *rank);
        let extent_values = extents
          .iter()
          .map(|index| bound_argument(*index, "an extent"))
          .collect::<CompileResult<Vec<_>>>()?;
        let count = self.emit_product(&extent_values, location);
        self.emit_ffi_pointer_contract_checks(raw, count, location);
        // A rank-1 `ref` preserves the returned pointer verbatim at any count
        // (F1.07): the program needs it to release the buffer with the library's
        // own deallocator. Every other zero-product result nulls the
        // descriptor's `ptr`: a rectangular empty shape has no word in which to
        // keep a pointer, and a `copy` never adopts the library's buffer. A
        // non-null pointer at a rectangular zero-product shape is the foreign
        // side's contract breach; it is dropped, never freed (F1.03).
        let pointer = match contract.mode {
          FfiReturnMode::Ref { .. } if *rank == 1 => raw,
          _ => self.select_nonempty_pointer(raw, count),
        };
        let descriptor =
          self.build_foreign_array_descriptor(&array_type, pointer, &extent_values)?;
        match contract.mode {
          // The library retains the original, so Lale owns an independent copy.
          FfiReturnMode::Copy => Ok(self.emit_dynamic_array_deep_copy(descriptor, &array_type)),
          // Non-owning: the program releases the buffer with the library's own
          // deallocator, never `free` (§3.3.2).
          FfiReturnMode::Ref { .. } => Ok(self.reference_to_descriptor(descriptor, array_type)),
        }
      }
      FfiReturnShape::Text { chars } => {
        let chars_value = bound_argument(*chars, "`chars`")?;
        self.emit_ffi_pointer_contract_checks(raw, chars_value, location);
        let bytes_value = self.emit_ffi_text_scan(raw, chars_value, location)?;
        let target = IrType::struct_ref("text");
        let descriptor = self
          .builder
          .build_struct_value("text", vec![raw, bytes_value, chars_value]);
        Ok(self.ffi_owned_or_reference(contract.mode, descriptor, target))
      }
      FfiReturnShape::Binary { bytes } => {
        let bytes_value = bound_argument(*bytes, "`bytes`")?;
        self.emit_ffi_pointer_contract_checks(raw, bytes_value, location);
        let target = IrType::struct_ref("binary");
        let descriptor = self
          .builder
          .build_struct_value("binary", vec![raw, bytes_value]);
        Ok(self.ffi_owned_or_reference(contract.mode, descriptor, target))
      }
    }
  }

  /// `copy` hands the descriptor to Lale ownership; `ref` stores it in a frame
  /// slot and yields a reference to that copy (LDP-0003 §3.3.2, §3.1.4).
  fn ffi_owned_or_reference(
    &mut self,
    mode: FfiReturnMode,
    descriptor: ValueId,
    target: IrType,
  ) -> ValueId {
    match mode {
      FfiReturnMode::Copy => self.builder.deep_copy(descriptor, target),
      FfiReturnMode::Ref { .. } => self.reference_to_descriptor(descriptor, target),
    }
  }

  /// Enforce the FFI return pointer contract (LDP-0003 §3.3.2).
  ///
  /// `(NULL, n > 0)` is a contract violation for every shape: a non-empty result
  /// must address a buffer, so the runtime rejects it rather than reading
  /// through null. A zero-count result may carry either null or a real pointer,
  /// and the shape rules decide what the descriptor keeps (see
  /// `select_nonempty_pointer`).
  fn emit_ffi_pointer_contract_checks(
    &mut self,
    raw: ValueId,
    count: ValueId,
    location: &SourceLocation,
  ) {
    let zero = self.builder.const_uint(IrType::U64, 0);
    let is_empty = self.builder.eq(count, zero);
    let address = self.builder.ptr_to_int(raw);
    let null_address = self.builder.const_int(IrType::I64, 0);
    let is_null = self.builder.eq(address, null_address);

    // A non-empty result must not be null: `is_empty || !is_null`.
    let non_null = self.builder.not(is_null);
    let allowed = self.builder.or(is_empty, non_null);
    self.builder.fail_unless(
      allowed,
      "FFI return: the foreign function returned a null pointer for a non-empty result \
       (LDP-0003 §3.3.2)",
      location.source_file.as_str(),
      location.line as i64,
      location.col as i64,
    );
  }

  /// The pointer word of an array result that owns nothing when empty: `raw`
  /// when the result has elements, null when its extent product is zero.
  ///
  /// A rectangular zero-product shape (F1.03) has no descriptor word in which a
  /// pointer could be kept and released, so a stray non-null return is dropped —
  /// never freed, never a crash. A zero-product `copy` likewise owns no payload,
  /// so keeping the library's pointer would make an owning value alias a foreign
  /// buffer and free it at scope exit.
  fn select_nonempty_pointer(&mut self, raw: ValueId, count: ValueId) -> ValueId {
    let zero = self.builder.const_uint(IrType::U64, 0);
    let is_empty = self.builder.eq(count, zero);
    let slot = self.builder.alloca(IrType::raw_ptr());
    let empty_block = self.builder.create_block("ffi.return.empty");
    let live_block = self.builder.create_block("ffi.return.live");
    let merge_block = self.builder.create_block("ffi.return.merge");
    self.builder.cond_br(is_empty, empty_block, live_block);

    self.builder.position_at(empty_block);
    let null = self.builder.const_null();
    self.builder.store(null, slot);
    self.builder.br(merge_block);

    self.builder.position_at(live_block);
    self.builder.store(raw, slot);
    self.builder.br(merge_block);

    self.builder.position_at(merge_block);
    self.builder.load(slot, IrType::raw_ptr())
  }

  /// Wrap a descriptor value in a non-owning reference: the reference is the
  /// address of a frame copy, and the payload stays the origin's (LDP-0003
  /// §3.1.4). Used for an FFI `ref` return, whose buffer is the library's.
  fn reference_to_descriptor(&mut self, descriptor: ValueId, target: IrType) -> ValueId {
    let slot = self.builder.alloca(target.clone());
    self.builder.store(descriptor, slot);
    self.builder.bitcast(slot, IrType::reference(target))
  }

  /// Build a dynamic-array descriptor value from a foreign pointer and the
  /// call's extent arguments. No payload is allocated: the pointer names the
  /// foreign buffer (LDP-0003 §3.3.2). Rank 1's spare `capacity` word equals the
  /// count, because a foreign buffer has no room to grow in place.
  fn build_foreign_array_descriptor(
    &mut self,
    array_type: &IrType,
    ptr: ValueId,
    extents: &[ValueId],
  ) -> CompileResult<ValueId> {
    let IrType::DynamicArray { rank, .. } = array_type else {
      ice!("build_foreign_array_descriptor called with non-array type '{array_type}'");
    };
    let rank = *rank;
    let fields = crate::ir::dynamic_array_descriptor_fields(rank).ok_or_else(|| {
      CompileError::Generic(format!(
        "no dynamic-array descriptor layout for rank {rank}"
      ))
    })?;
    if extents.len() as u64 != rank {
      ice!(
        "FFI array return binds {} extent(s) for rank {rank}",
        extents.len()
      );
    }
    let first_extent = *extents
      .first()
      .ok_or_else(|| CompileError::Generic("an FFI array return binds no extent".to_string()))?;
    let mut words = Vec::with_capacity(fields.len());
    for field in fields {
      let word = match field.name.as_str() {
        "ptr" => ptr,
        "rank" => self.builder.const_uint(IrType::U64, rank),
        "count" => first_extent,
        "capacity" => first_extent,
        name if name.starts_with("count_") => {
          let dimension = match name["count_".len()..].parse::<usize>() {
            Ok(dimension) if dimension >= 1 => dimension,
            _ => ice!("malformed dynamic-array descriptor field '{name}'"),
          };
          *extents.get(dimension - 1).ok_or_else(|| {
            CompileError::Generic(format!(
              "descriptor field '{name}' has no extent ({} supplied for rank {rank})",
              extents.len()
            ))
          })?
        }
        name => ice!("unexpected dynamic-array descriptor field '{name}' for rank {rank}"),
      };
      words.push(word);
    }
    Ok(
      self
        .builder
        .build_dynamic_array_value(array_type.clone(), words),
    )
  }

  /// Declare the FFI text scan hook if needed and ask it for the byte length of
  /// the first `chars` code points (LDP-0003 §3.3.2). The hook answers
  /// `chars == 0` without dereferencing the pointer.
  fn emit_ffi_text_scan(
    &mut self,
    ptr: ValueId,
    chars: ValueId,
    location: &SourceLocation,
  ) -> CompileResult<ValueId> {
    const HOOK: &str = "__lale_text_scan_bytes";
    if !self.builder.module().has_extern_func(HOOK) {
      self
        .builder
        .module_mut()
        .add_extern_func(crate::ir::ExternFunc::new(
          HOOK,
          vec![IrType::raw_ptr(), IrType::U64],
          IrType::U64,
        ));
    }
    Ok(self.builder.call_named_at(
      HOOK,
      vec![ptr, chars],
      IrType::U64,
      &location.source_file,
      location.line as i64,
      location.col as i64,
    ))
  }

  /// Whether an expression denotes existing array storage (an lvalue) rather than
  /// a temporary. A by-value parameter deep-copies an lvalue argument and moves
  /// an rvalue one (LDP-0003 §3.1.2).
  fn is_dynamic_array_lvalue(&self, expr: &Expr) -> bool {
    match expr {
      Expr::Identifier(_) | Expr::ArrayIndex(_) => true,
      // `.dimensions` on an array is a freshly owned temporary, not storage;
      // a user field of that name is ordinary storage.
      Expr::MemberAccess(access) => {
        !(access.member.node == "dimensions"
          && is_array_type_str(Self::effective_type_spelling(
            &self.lookup_expr_type(&access.object),
          )))
      }
      Expr::Grouped(inner) => self.is_dynamic_array_lvalue(inner),
      _ => false,
    }
  }

  /// Universal qualified name lookup without fallbacks
  /// Finds any function by matching argument types to build a qualified name.
  /// This works for all functions (builtins, stdlib, user-defined), not just builtins.
  /// Returns Some(qualified_name) if function is found, None if not found.
  /// Does NOT fall back to unqualified names or fuzzy matching.
  fn find_qualified_function_by_args(
    &self,
    unqualified_name: &str,
    arg_values: &[ValueId],
  ) -> Option<String> {
    // Get the types of the arguments
    let arg_types: Vec<String> = arg_values
      .iter()
      .map(|val| {
        let ir_type = self.get_value_type(*val);
        self.ir_type_to_type_name_string(&ir_type)
      })
      .collect();

    // Build a qualified name by appending parameter type names
    if arg_types.is_empty() {
      // No arguments - look for unqualified function
      if self
        .builder
        .module()
        .function_by_name(unqualified_name)
        .is_some()
      {
        return Some(unqualified_name.to_string());
      }
      return None;
    }

    // Build the qualified name (e.g., __lale_i64_to_str). The components go
    // through the shared sanitiser so a call target matches the (sanitised)
    // definition name and stays tokenizer-safe in printed IR.
    let arg_type_refs: Vec<&str> = arg_types.iter().map(String::as_str).collect();
    let qualified_name =
      crate::semantic_analysis::QualifiedFunctionName::new(unqualified_name, arg_type_refs).0;

    if self
      .builder
      .module()
      .function_by_name(&qualified_name)
      .is_some()
    {
      return Some(qualified_name);
    }

    // REMOVED: Dangerous fallbacks to unqualified names or fuzzy matching
    // If the qualified name isn't found, the function call is invalid.
    // All legitimate calls should have their exact signature in the module.
    None
  }

  /// Deprecated: This method had dangerous fallbacks that masked errors.
  /// Use find_qualified_function_by_args() instead.
  #[deprecated(
    since = "0.1.0",
    note = "Use find_qualified_function_by_args() - this had dangerous fallbacks"
  )]
  #[allow(dead_code)]
  fn find_builtin_function_by_args(
    &self,
    unqualified_name: &str,
    arg_values: &[ValueId],
  ) -> Option<String> {
    // Delegate to universal function lookup
    self.find_qualified_function_by_args(unqualified_name, arg_values)
  }

  /// Convert an IR type to a type name string for qualification purposes.
  /// Used to build qualified function names like __lale_i64_to_str.
  fn ir_type_to_type_name_string(&self, ir_type: &IrType) -> String {
    match ir_type {
      IrType::I8 => "i8".to_string(),
      IrType::U8 => "u8".to_string(),
      IrType::I16 => "i16".to_string(),
      IrType::U16 => "u16".to_string(),
      IrType::I32 => "i32".to_string(),
      IrType::U32 => "u32".to_string(),
      IrType::I64 => "i64".to_string(),
      IrType::U64 => "u64".to_string(),
      IrType::Byte => "byte".to_string(),
      IrType::F16 => "f16".to_string(),
      IrType::F32 => "f32".to_string(),
      IrType::F64 => "f64".to_string(),
      IrType::Bool => "bool".to_string(),
      IrType::Char => "char".to_string(),
      IrType::Ptr(_) => "pointer".to_string(),
      IrType::Array { .. } => "array".to_string(),
      IrType::DynamicArray { .. } => "array".to_string(),
      IrType::Lexicon { key, value } => format!(
        "lexicon of {} to {}",
        self.ir_type_to_source_spelling(key),
        self.ir_type_to_source_spelling(value)
      ),
      IrType::Reference { .. } => "ref of array".to_string(),
      IrType::Void => "void".to_string(),
      IrType::Struct { name } => name.clone(),
      IrType::Optional(inner) => format!("{}?", self.ir_type_to_type_name_string(inner)),
      IrType::Fn { params, ret } => {
        let params = params
          .iter()
          .map(|param| self.ir_type_to_type_name_string(param))
          .collect::<Vec<_>>()
          .join(", ");
        format!(
          "fn ({params}) returns {}",
          self.ir_type_to_type_name_string(ret)
        )
      }
    }
  }

  /// Render an IR type as the source-level spelling used by type strings.
  ///
  /// Unlike [`Self::ir_type_to_type_name_string`], arrays keep their element and
  /// extents, so the result can be fed back to `is_array_type_str`,
  /// `extract_array_dimensions`, and the dynamic-array helpers.
  fn ir_type_to_source_spelling(&self, ir_type: &IrType) -> String {
    match ir_type {
      IrType::Array { .. } => {
        // The IR nests arrays innermost-size-last; the rendered source spelling
        // lists extents outermost first, so collect sizes while descending and
        // append them after the base type.
        let mut sizes = Vec::new();
        let mut current = ir_type;
        while let IrType::Array { element, size } = current {
          sizes.push(*size);
          current = element;
        }
        let dimensions: String = sizes.iter().map(|size| format!("[{size}]")).collect();
        format!("{}{dimensions}", self.ir_type_to_source_spelling(current))
      }
      IrType::DynamicArray { element, rank } => {
        let prefix = if *rank > 1 {
          format!("{rank}D ")
        } else {
          String::new()
        };
        format!(
          "{prefix}array of {}",
          self.ir_type_to_source_spelling(element)
        )
      }
      // The optional marker needs the *full* inner spelling: an array's short
      // name is the bare word `array`, which no type parser accepts, and the
      // resize paths read the inner spelling back to recover the element type.
      IrType::Optional(inner) => {
        format!("{}?", self.ir_type_to_source_spelling(inner))
      }
      IrType::Reference { target } => {
        format!("ref of {}", self.ir_type_to_source_spelling(target))
      }
      IrType::Lexicon { key, value } => {
        format!(
          "lexicon of {} to {}",
          self.ir_type_to_source_spelling(key),
          self.ir_type_to_source_spelling(value)
        )
      }
      other => self.ir_type_to_type_name_string(other),
    }
  }

  /// Check if a name refers to a zero-argument function in the IR module.
  /// Used as a fallback when variable lookup fails for an `Expr::Identifier`.
  fn is_zero_arg_function(&self, name: &str) -> bool {
    for func in &self.builder.module().functions {
      if func.name == name && func.params.is_empty() {
        return true;
      }
    }
    for func in &self.builder.module().extern_funcs {
      if func.name == name && func.params.is_empty() {
        return true;
      }
    }
    false
  }

  /// Call a zero-argument function by name, returning its result value.
  fn call_zero_arg_function(&mut self, name: &str) -> ValueId {
    let return_type = self
      .builder
      .module()
      .functions
      .iter()
      .find(|f| f.name == name)
      .map(|f| f.return_type.clone())
      .or_else(|| {
        self
          .builder
          .module()
          .extern_funcs
          .iter()
          .find(|f| f.name == name)
          .map(|f| f.return_type.clone())
      })
      .unwrap_or_else(|| {
        ice!("call_zero_arg_function: function '{}' not found in module functions or extern_funcs — semantic analysis should have caught this", name);
      });
    self.builder.call_named(name, vec![], return_type)
  }

  /// Convert a type name to an IR type (delegates to the pure mapping).
  fn type_name_to_ir_type(&self, type_name: &TypeName) -> IrType {
    type_name_to_ir_type_free(type_name)
  }

  /// Compute the byte size of an IR type (for struct layout).
  fn ir_type_size(&self, ty: &IrType) -> i64 {
    match ty {
      IrType::Array { element, size } => self.ir_type_size(element) * (*size as i64),
      IrType::Struct { name } => match self.builder.module().type_size(ty) {
        Some(size) => size as i64,
        None => ice!("ir_type_size: struct '{}' layout unavailable", name),
      },
      IrType::I8 | IrType::U8 | IrType::Byte | IrType::Bool => 1,
      IrType::I16 | IrType::U16 | IrType::F16 => 2,
      IrType::I32 | IrType::U32 | IrType::F32 | IrType::Char => 4,
      IrType::I64 | IrType::U64 | IrType::F64 | IrType::Ptr(_) => 8,
      IrType::Fn { .. } => 8,
      IrType::Reference { .. } => 8,
      IrType::Void => 0,
      IrType::Optional(_) => match self.builder.module().type_size(ty) {
        Some(size) => size as i64,
        None => ice!("ir_type_size: optional layout unavailable for '{:?}'", ty),
      },
      IrType::DynamicArray { rank, .. } => match crate::ir::dynamic_array_descriptor_size(*rank) {
        Some(bytes) => bytes as i64,
        None => ice!("ir_type_size: invalid dynamic-array rank {rank}"),
      },
      IrType::Lexicon { .. } => crate::lexicon::DESCRIPTOR_SIZE as i64,
    }
  }

  /// Generate a call to the appropriate int-to-string conversion function.
  /// For signed integers (is_unsigned=false): sign-extends to i64, calls __lale_i64_to_str_i64.
  /// For unsigned integers (is_unsigned=true): zero-extends to u64, calls __lale_u64_to_str_u64.
  fn call_int_to_str(&mut self, value: ValueId, value_type: &IrType, is_unsigned: bool) -> ValueId {
    if is_unsigned {
      let target = IrType::U64;
      let converted = if *value_type == target {
        value
      } else {
        self.builder.zext(value, target.clone())
      };
      self.builder.call_named(
        "__lale_u64_to_str_u64",
        vec![converted],
        IrType::struct_ref("text"),
      )
    } else {
      let target = IrType::I64;
      let converted = if *value_type == target {
        value
      } else {
        self.builder.sext(value, target.clone())
      };
      self.builder.call_named(
        "__lale_i64_to_str_i64",
        vec![converted],
        IrType::struct_ref("text"),
      )
    }
  }

  /// Start building a new function.
  fn _start_function(&mut self, name: &str, return_type: IrType, linkage: Linkage) {
    self.builder.start_function(name, return_type, linkage);
  }

  /// The scalar spelling used for the storage-size lookup.
  ///
  /// Array types are handled before this helper is reached, so the result is the
  /// input itself (trimmed): examples `i32` → `i32`, `array of i32` → the whole
  /// spelling.
  fn extract_base_type<'b>(&self, type_str: &'b str) -> &'b str {
    type_str.trim()
  }

  /// Public version of extract_base_type for testing
  #[doc(hidden)]
  pub fn extract_base_type_pub<'b>(&self, type_str: &'b str) -> &'b str {
    self.extract_base_type(type_str)
  }

  /// Public version of type_string_to_ir_type for testing
  #[doc(hidden)]
  pub fn type_string_to_ir_type_pub(&self, type_str: &str) -> IrType {
    self.type_string_to_ir_type(type_str)
  }

  /// Convert a type string to IrType.
  /// Handles base types like "i32", "f64", "u8", etc.
  fn type_string_to_ir_type(&self, type_str: &str) -> IrType {
    match type_str {
      "u8" => IrType::U8,
      "i8" => IrType::I8,
      "u16" => IrType::U16,
      "i16" => IrType::I16,
      "u32" => IrType::U32,
      "i32" => IrType::I32,
      "u64" => IrType::U64,
      "i64" => IrType::I64,
      "f16" => IrType::F16,
      "f32" => IrType::F32,
      "f64" => IrType::F64,
      "bool" => IrType::Bool,
      "text" => IrType::struct_ref("text"),
      "binary" => IrType::struct_ref("binary"),
      "nothing" | "void" => IrType::Void,
      "byte" => IrType::Byte,
      "char" => IrType::Char,
      "ptr" | "pointer" => IrType::raw_ptr(),
      other if other.trim().starts_with("fn (") => {
        let info =
          match crate::semantic_analysis::type_compatibility::parse_function_type_info(other) {
            Some(info) => info,
            None => ice!(
              "type_string_to_ir_type: malformed function pointer type '{}'",
              other
            ),
          };
        let params = info
          .parameters
          .iter()
          .map(|(ty, _unit)| self.type_string_to_ir_type(ty))
          .collect();
        let ret = match &info.return_type {
          Some(ret) => self.type_string_to_ir_type(ret),
          None => IrType::Void,
        };
        IrType::fn_type(params, ret)
      }
      other => {
        // A reference type keeps its source spelling (`ref of array of i32`,
        // `readonly ref of ...`); the wrapper is part of the value's type
        // (LDP-0003 §3.1.4). Strip it first so the target's spelling is parsed
        // by the same rules as an owning value.
        if let Some((_readonly, inner)) = TypeInference::strip_reference_prefix(other) {
          return IrType::reference(self.type_string_to_ir_type(inner));
        }
        // Check if this is a custom struct type (registered via type layouts)
        if self.type_layouts.contains_key(other) || self.enum_types.contains(other) {
          return IrType::struct_ref(other);
        }
        // Handle lexicon types: "lexicon of text to T" (LDP-0005 §2.1).
        // Checked before the optional suffix so `lexicon of text to text?` is
        // a lexicon whose value type is optional, not an optional lexicon.
        if let Some((key, value)) = lexicon_type_parts(other) {
          if key != "text" {
            ice!(
              "lexicon key type '{}' is not text — semantic analysis should have rejected it",
              key
            );
          }
          let key_ty = self.type_string_to_ir_type(key);
          return IrType::lexicon(key_ty, self.type_string_to_ir_type(value));
        }
        // Handle optional types: "f64?" → Optional(F64)
        if let Some(inner) = other.strip_suffix('?') {
          return IrType::Optional(Box::new(self.type_string_to_ir_type(inner)));
        }
        // Handle array types: `array of T` / `ND array of T`, including the
        // nested jagged `array of array of T` (LDP-0003 §4.2).
        if let Some(inner) = other.strip_prefix("array of ") {
          return IrType::dynamic_array(self.type_string_to_ir_type(inner), 1);
        }
        if let Some(space) = other.find("D array of ")
          && let Ok(rank) = other[..space].parse::<u64>()
        {
          let inner = &other[space + "D array of ".len()..];
          return IrType::dynamic_array(self.type_string_to_ir_type(inner), rank);
        }
        // "unknown" is a sentinel from lookup_expr_type — callers should guard before here
        if other == "unknown" {
          ice!(
            "type_string_to_ir_type called with 'unknown' — caller must check for unknown before type conversion"
          );
        }
        ice!(
          "Unknown type '{}' in type_string_to_ir_type — semantic analysis should have rejected unknown types",
          other
        );
      }
    }
  }

  /// Recursively unwrap an array type to its innermost (non-array) element type.
  fn innermost_array_element(mut ty: &IrType) -> IrType {
    while let IrType::Array { element, .. } = ty {
      ty = element;
    }
    ty.clone()
  }

  /// Derive the row-major dimension list (outermost first) from an IR array type.
  fn array_dimensions_from_ir_type(mut ty: &IrType) -> Vec<i64> {
    let mut dims = Vec::new();
    while let IrType::Array { element, size } = ty {
      dims.push(*size as i64);
      ty = element;
    }
    dims
  }

  /// The IR type of an `inline` array field of `object_type`.
  ///
  /// Only an `inline` field has a fixed `IrType::Array` in a struct layout —
  /// every other array-valued field is gated or a descriptor — so the layout is
  /// the authority here (LDP-0003 §3.2.1).
  fn inline_field_ir_type(&self, object_type: &str, field: &str) -> Option<IrType> {
    let object_type = Self::effective_type_spelling(object_type);
    if let Some(layout) = self.type_layouts.get(object_type)
      && let Some(index) = layout.field_names.iter().position(|name| name == field)
    {
      return match layout.field_types.get(index) {
        Some(field_type @ IrType::Array { .. }) => Some(field_type.clone()),
        _ => None,
      };
    }
    match self
      .builder
      .module()
      .struct_def(object_type)
      .and_then(|definition| definition.fields.iter().find(|(name, _)| name == field))
      .map(|(_, field_type)| field_type)
    {
      Some(field_type @ IrType::Array { .. }) => Some(field_type.clone()),
      _ => None,
    }
  }

  /// Render the source spelling of an `inline` field's reference type:
  /// `ref of array of i32`, or `ref of 2D array of f64` (LDP-0003 §3.2.2).
  fn fixed_array_reference_spelling(&self, field_ir: &IrType) -> String {
    let rank = Self::array_dimensions_from_ir_type(field_ir).len();
    let element = Self::innermost_array_element(field_ir);
    let prefix = if rank > 1 {
      format!("{rank}D ")
    } else {
      String::new()
    };
    format!(
      "ref of {prefix}array of {}",
      self.ir_type_to_source_spelling(&element)
    )
  }

  /// True when `expr` is a read of an `inline` array field.
  fn is_inline_field_read(&self, expr: &Expr) -> bool {
    match expr {
      Expr::MemberAccess(acc) => {
        let object_type = self.lookup_expr_type(&acc.object);
        self
          .inline_field_ir_type(&object_type, &acc.member.node)
          .is_some()
      }
      Expr::Grouped(inner) => self.is_inline_field_read(inner),
      _ => false,
    }
  }

  /// Materialise a **view descriptor** over an `inline` field's bytes
  /// (LDP-0003 §3.2.2): `{ ptr = field address, rank = N, count_i = extents }`,
  /// with `capacity` equal to the count at rank 1.
  ///
  /// The descriptor lives in a frame slot and owns nothing — the bytes remain
  /// the struct's, so it is never destroyed. A stored struct supplies its typed
  /// field pointer; an rvalue struct's in-register array value is first placed
  /// in a fixed-array slot so the descriptor has something to address.
  ///
  /// Returns the slot (a `ptr<array<…>>`) and the descriptor's IR type.
  fn inline_field_descriptor_slot(
    &mut self,
    object: &Expr,
    field_name: &str,
    field_ir: &IrType,
  ) -> CompileResult<(ValueId, IrType)> {
    let raw_object_type = self.lookup_expr_type(object);
    let object_type = Self::effective_type_spelling(&raw_object_type).to_string();
    let effective_ir_type = self.type_string_to_ir_type(&object_type);
    let (field_index, _field_type, struct_name) =
      self.struct_field_layout(&effective_ir_type, field_name)?;

    let field_address = if Self::is_addressable_struct_object(object) {
      let (base, _base_type) = self.dereferenced_place_address(object)?;
      let base = self.ensure_raw_pointer(base);
      let typed_ptr =
        self
          .builder
          .get_field_ptr_typed(base, struct_name, field_index, field_ir.clone());
      self.builder.bitcast(typed_ptr, IrType::raw_ptr())
    } else {
      // An rvalue struct has no address: materialise the field's value in a
      // slot and point the descriptor at it, for the statement's lifetime.
      let object_value = self.try_generate_expr_with_resolved_type(object, None)?;
      let field_value =
        self
          .builder
          .extract_field(object_value, &struct_name, field_index, field_ir.clone());
      let slot = self.builder.alloca(field_ir.clone());
      self.builder.store(field_value, slot);
      self.builder.bitcast(slot, IrType::raw_ptr())
    };

    let dims = Self::array_dimensions_from_ir_type(field_ir);
    let rank = dims.len() as u64;
    let element = Self::innermost_array_element(field_ir);
    let descriptor_type = IrType::dynamic_array(element, rank);
    let Some(fields) = crate::ir::dynamic_array_descriptor_fields(rank) else {
      ice!("inline field view: no descriptor layout for rank {rank}");
    };

    let slot = self.builder.alloca(descriptor_type.clone());
    for field in fields {
      let word = match field.name.as_str() {
        "ptr" => field_address,
        "rank" => self.builder.const_uint(IrType::U64, rank),
        "capacity" => match dims.first() {
          Some(count) => self.builder.const_uint(IrType::U64, *count as u64),
          None => ice!("inline field view: a rankless array has no capacity"),
        },
        name if name.starts_with("count") => {
          // Rank 1 names its single word `count`; a rectangular rank names
          // them `count_1` … `count_N` (ABI §3.2).
          let dimension = if name == "count" {
            1
          } else {
            match name
              .strip_prefix("count_")
              .map(|index| index.parse::<usize>())
            {
              Some(Ok(dimension)) => dimension,
              _ => {
                return Err(CompileError::Generic(format!(
                  "inline field view: malformed descriptor word '{name}'"
                )));
              }
            }
          };
          let extent = match dimension.checked_sub(1).and_then(|index| dims.get(index)) {
            Some(extent) => *extent,
            None => ice!("inline field view: no extent {dimension} for rank {rank}"),
          };
          self.builder.const_uint(IrType::U64, extent as u64)
        }
        other => {
          return Err(CompileError::Generic(format!(
            "unexpected descriptor word '{other}' for an inline field view"
          )));
        }
      };
      let target = self.add_descriptor_offset(slot, field.offset);
      self.builder.store(word, target);
    }
    Ok((slot, descriptor_type))
  }

  /// The `Reference` value for an `inline` field read (LDP-0003 §3.2.2).
  fn inline_field_reference(&mut self, expr: &Expr) -> CompileResult<ValueId> {
    let Expr::MemberAccess(access) = expr else {
      return Err(CompileError::Generic(
        "an inline field view requires a field access".to_string(),
      ));
    };
    let object_type = self.lookup_expr_type(&access.object);
    let Some(field_ir) = self.inline_field_ir_type(&object_type, &access.member.node) else {
      return Err(CompileError::Generic(format!(
        "'{}' is not an inline array field of '{object_type}'",
        access.member.node
      )));
    };
    let (slot, descriptor_type) =
      self.inline_field_descriptor_slot(&access.object, &access.member.node, &field_ir)?;
    Ok(
      self
        .builder
        .bitcast(slot, IrType::reference(descriptor_type)),
    )
  }

  /// Compile the 0-based row-major element index of a fixed-array access and
  /// emit the per-dimension bounds checks.
  ///
  /// The index is in elements, not bytes, so both representations of a fixed
  /// array (an address, or an in-register value) share one computation: an
  /// address multiplies by the element size and adds, while a value extracts
  /// the element directly. The checks are 1-based against the compile-time
  /// extents, exactly as the fixed-array path has always performed them.
  fn fixed_array_linear_index(
    &mut self,
    array_ty: &IrType,
    indices: &[Expr],
    location: &SourceLocation,
  ) -> CompileResult<(ValueId, IrType)> {
    let element_type = Self::innermost_array_element(array_ty);
    let dimensions = Self::array_dimensions_from_ir_type(array_ty);

    let mut total = self.builder.const_int(IrType::I64, 0);
    let mut index_values = Vec::with_capacity(indices.len());
    for (dim_idx, index_expr) in indices.iter().enumerate() {
      let index_val = self.try_generate_expr_with_resolved_type(index_expr, Some(&IrType::I64))?;
      index_values.push(index_val);

      // Convert 1-based index to 0-based, in the index's own type.
      let idx_type = self.get_value_type(index_val);
      let one_typed = match idx_type.clone() {
        IrType::I32 => self.builder.const_int(IrType::I32, 1),
        IrType::I64 => self.builder.const_int(IrType::I64, 1),
        IrType::U32 => self.builder.const_uint(IrType::U32, 1),
        IrType::U64 => self.builder.const_uint(IrType::U64, 1),
        _ => self.builder.const_int(IrType::I64, 1),
      };
      let zero_based_index = self.builder.sub(index_val, one_typed, idx_type.clone());

      // For dimension i, the stride is the product of dimensions[i+1..n].
      let mut stride = 1i64;
      for dim in dimensions.iter().skip(dim_idx + 1) {
        stride *= dim;
      }

      let zero_based_i64 = match idx_type.clone() {
        IrType::I64 => zero_based_index,
        IrType::U64 => self.builder.bitcast(zero_based_index, IrType::I64),
        IrType::I32 => self.builder.sext(zero_based_index, IrType::I64),
        IrType::U32 => {
          let as_i32 = self.builder.bitcast(zero_based_index, IrType::I32);
          self.builder.zext(as_i32, IrType::I64)
        }
        IrType::I16 => self.builder.sext(zero_based_index, IrType::I64),
        IrType::U16 => {
          let as_i16 = self.builder.bitcast(zero_based_index, IrType::I16);
          self.builder.zext(as_i16, IrType::I64)
        }
        IrType::I8 => self.builder.sext(zero_based_index, IrType::I64),
        IrType::U8 => {
          let as_i8 = self.builder.bitcast(zero_based_index, IrType::I8);
          self.builder.zext(as_i8, IrType::I64)
        }
        _ => {
          ice!(
            "Unhandled index type {:?} in array offset computation — semantic analysis should have validated index types",
            idx_type
          );
        }
      };

      let stride_const = self.builder.const_int(IrType::I64, stride);
      let dim_offset = self.builder.mul(zero_based_i64, stride_const, IrType::I64);
      total = self.builder.add(total, dim_offset, IrType::I64);
    }

    for (dim_idx, index_val) in index_values.iter().enumerate() {
      if dim_idx < dimensions.len() {
        let dim_size = self.builder.const_int(IrType::I64, dimensions[dim_idx]);
        self.builder.bounds_check(
          *index_val,
          dim_size,
          "array index out of bounds",
          location.source_file.clone(),
          location.line as i64,
          location.col as i64,
        );
      }
    }

    Ok((total, element_type))
  }

  /// Generate constructor function for a type.
  /// This creates a function that takes all fields as parameters and returns the type.
  fn generate_type_constructor(&mut self, type_def: &TypeDefStmt) {
    let type_name = &type_def.name.node;

    // Build layout for type fields
    let mut field_names = Vec::new();
    let mut field_types = Vec::new();
    let mut struct_fields = Vec::new();

    for field in &type_def.fields {
      field_names.push(field.name.node.clone());
      let ir_type = if field.is_inline {
        inline_field_ir_type(&field.field_type)
      } else {
        self.type_name_to_ir_type(&field.field_type)
      };

      // Store all field types directly (including str by value)
      field_types.push(ir_type.clone());
      struct_fields.push((field.name.node.clone(), ir_type.clone()));
    }

    let field_units: Vec<Option<String>> = type_def
      .fields
      .iter()
      .map(|f| f.unit.as_ref().map(|u| u.raw.clone()))
      .collect();

    // Add the struct definition to the IR module
    let mut struct_def = crate::ir::module::StructDef::new(type_name.clone());
    struct_def.fields = struct_fields;
    struct_def.field_units = field_units.clone();
    self.builder.module_mut().add_struct(struct_def);

    // Store the layout for later use in field access
    self.type_layouts.insert(
      type_name.clone(),
      TypeLayout {
        field_names: field_names.clone(),
        field_types: field_types.clone(),
        field_units,
      },
    );

    // Save the current function context (in case we're inside main)
    let prev_func = self.builder.get_current_func();
    let prev_block = self.builder.get_current_block();

    // Start a new function for the constructor
    // The constructor returns the struct value directly (the interpreter will handle the calling convention)
    let struct_type = IrType::struct_ref(type_name);
    self._start_function(type_name, struct_type.clone(), Linkage::Internal);
    self.push_scope();

    // Add parameters for each field and track them
    // For text fields: parameter is ptr<str> but we need to load the text value
    let mut field_values = Vec::new();
    for (field_idx, field) in type_def.fields.iter().enumerate() {
      let field_name = field.name.node.clone();
      let field_ir_type = if field.is_inline {
        inline_field_ir_type(&field.field_type)
      } else {
        self.type_name_to_ir_type(&field.field_type)
      };
      let is_text_field = matches!(&field_ir_type, IrType::Struct { name } if name == "text");

      // For text fields, the parameter is Ptr(str) because strings are
      // passed as pointers to stack-allocated text structs
      let param_type = if is_text_field {
        IrType::ptr(IrType::struct_ref("text"))
      } else {
        field_ir_type.clone()
      };

      self
        .builder
        .add_param(&field_name, param_type.clone(), None);

      // Get the param value ID at the specific index
      let param_val = if let Some(func) = self.builder.get_current_func()
        && let Some(fn_def) = self
          .builder
          .module()
          .functions
          .iter()
          .find(|f| f.id == func)
        && let Some(param) = fn_def.params.get(field_idx)
      {
        param.value_id
      } else {
        // Fallback: create a placeholder zero value
        self.builder.const_int(field_ir_type.clone(), 0)
      };

      // For text fields, load the text value from the pointer
      if is_text_field {
        let loaded_text = self.builder.load(param_val, IrType::struct_ref("text"));
        field_values.push(loaded_text);
      } else {
        field_values.push(param_val);
      }
    }

    // Build the struct directly from field values and return it
    let struct_value = self.builder.build_struct_value(type_name, field_values);
    self.builder.ret(struct_value);

    self.pop_scope();

    // Restore previous function context
    self.builder.set_current_func(prev_func);
    self.builder.set_current_block(prev_block);
  }

  /// Generate constructor functions for each enum variant.
  ///
  /// For an enum `Shape` with variants `Circle(f64)` and `Point`:
  /// - Registers `Shape` as a struct with fields {tag: i32, payload: Shape__Variant}
  /// - Creates constructors `Shape__Circle(field0 as f64) returns Shape` and `Shape__Point() returns Shape`
  /// - The discriminant is the 0-based position in the variant list.
  fn generate_enum_constructors(&mut self, enum_def: &EnumDefStmt) {
    let enum_name = &enum_def.name.node;
    let num_variants = enum_def.variants.len();

    // Track this as an enum type for debug output dispatch
    self.enum_types.insert(enum_name.to_string());
    // Track variant names and their discriminant indices for branch statement lowering
    self.enum_variants.insert(
      enum_name.to_string(),
      enum_def
        .variants
        .iter()
        .enumerate()
        .map(|(idx, v)| (v.name.node.clone(), idx))
        .collect(),
    );

    if num_variants == 0 {
      return;
    }

    // Size the payload region in **bytes**, not in field count. Every variant places
    // its discriminant at offset 0 and its payload from offset 8, and each payload
    // field starts on a word boundary (the variant struct is word-aligned, T-044),
    // so a region that is at least as large as the widest variant's payload is
    // enough. Every field read and write goes through the active variant's own
    // layout.
    let mut max_payload_bytes: u64 = 0;
    for variant in &enum_def.variants {
      let mut bytes: u64 = 0;
      for field in &variant.fields {
        let ir_type = self.type_name_to_ir_type(&field.type_annotation);
        bytes = crate::ir::module::align_up(bytes, 8);
        bytes += self.ir_type_size(&ir_type).max(0) as u64;
      }
      max_payload_bytes = max_payload_bytes.max(bytes);
    }
    let max_fields = 1 + (max_payload_bytes.div_ceil(8)) as usize;
    let enum_struct_fields: Vec<(String, IrType)> = (0..max_fields)
      .map(|i| (format!("__f{}", i), IrType::I64))
      .collect();
    let mut enum_struct_def = crate::ir::module::StructDef::new(enum_name.to_string());
    enum_struct_def.fields = enum_struct_fields.clone();
    enum_struct_def.field_units = vec![None; max_fields];
    self.builder.module_mut().add_struct(enum_struct_def);
    self.type_layouts.insert(
      enum_name.to_string(),
      TypeLayout {
        field_names: enum_struct_fields.iter().map(|(n, _)| n.clone()).collect(),
        field_types: enum_struct_fields.iter().map(|(_, t)| t.clone()).collect(),
        field_units: vec![None; max_fields],
      },
    );

    // Register each variant as a type with a constructor (like regular type_defs)
    for (disc_idx, variant) in enum_def.variants.iter().enumerate() {
      let variant_type_name = format!("{}__{}", enum_name, variant.name.node);

      // Build the full-signature constructor name (matching the name the
      // analyzer registered in the symbol table: source spellings plus units,
      // sanitised by the shared mangler). An IR type name is not the
      // symbol-table spelling — a `2D array of f64` field would render as
      // `2D array<f64>` — so the source spelling has to come from the
      // annotation itself.
      let qualified_ctor_name = crate::semantic_analysis::QualifiedFunctionName::from_parameters(
        &variant_type_name,
        &variant.fields,
      )
      .0;

      // Build layout for variant fields (field 0 = __discriminant: i64)
      let mut field_names = Vec::new();
      let mut field_types = Vec::new();
      let mut field_units: Vec<Option<String>> = vec![None]; // discriminant has no unit
      let mut struct_fields: Vec<(String, IrType)> =
        vec![("__discriminant".to_string(), IrType::I64)];

      for field in &variant.fields {
        let ir_type = self.type_name_to_ir_type(&field.type_annotation);
        field_names.push(field.name.node.clone());
        field_types.push(ir_type.clone());
        field_units.push(field.unit.as_ref().map(|u| u.raw.clone()));
        struct_fields.push((field.name.node.clone(), ir_type.clone()));
      }

      // Add the variant struct definition to the IR module. Its payload fields are
      // word-aligned so the enum's fixed eight-byte-word slot can represent every
      // one of them: a field at a non-multiple-of-8 offset would be invisible to a
      // flat (word-indexed) load of the enum (T-044).
      let mut struct_def = crate::ir::module::StructDef::new(variant_type_name.clone());
      struct_def.fields = struct_fields;
      struct_def.field_units = field_units.clone();
      struct_def.word_aligned = true;
      self.builder.module_mut().add_struct(struct_def);

      // Store the layout for later use in field access
      self.type_layouts.insert(
        variant_type_name.clone(),
        TypeLayout {
          field_names: field_names.clone(),
          field_types: field_types.clone(),
          field_units: field_units.clone(),
        },
      );

      // Save the current function context
      let prev_func = self.builder.get_current_func();
      let prev_block = self.builder.get_current_block();

      // Start a new function for the variant constructor
      // Returns the variant struct value
      let variant_struct_type = IrType::struct_ref(&variant_type_name);
      self._start_function(
        &qualified_ctor_name,
        variant_struct_type.clone(),
        Linkage::Internal,
      );
      self.push_scope();

      // Add parameters for each field
      let mut field_values = Vec::new();
      for (field_idx, field) in variant.fields.iter().enumerate() {
        let field_ir_type = self.type_name_to_ir_type(&field.type_annotation);
        let is_text_field = matches!(&field_ir_type, IrType::Struct { name } if name == "text");

        let param_type = if is_text_field {
          IrType::ptr(IrType::struct_ref("text"))
        } else {
          field_ir_type.clone()
        };

        self
          .builder
          .add_param(&field.name.node, param_type.clone(), None);

        let param_val = if let Some(func) = self.builder.get_current_func()
          && let Some(fn_def) = self
            .builder
            .module()
            .functions
            .iter()
            .find(|f| f.id == func)
          && let Some(param) = fn_def.params.get(field_idx)
        {
          param.value_id
        } else {
          self.builder.const_int(field_ir_type.clone(), 0)
        };

        if is_text_field {
          let loaded_text = self.builder.load(param_val, IrType::struct_ref("text"));
          field_values.push(loaded_text);
        } else {
          field_values.push(param_val);
        }
      }

      // Prepend discriminant value (variant index as i64) to field_values
      let disc_val = self.builder.const_int(IrType::I64, disc_idx as i64);
      let mut all_field_values = vec![disc_val];
      all_field_values.extend(field_values);

      // Build the variant struct and return it
      let struct_value = self
        .builder
        .build_struct_value(&variant_type_name, all_field_values);
      self.builder.ret(struct_value);

      self.pop_scope();

      // Restore previous function context
      self.builder.set_current_func(prev_func);
      self.builder.set_current_block(prev_block);

      // Generate a simple-name wrapper function (e.g. "Red" → calls "Color__Red",
      // "Circle_f64" → calls "Shape__Circle_f64"). The wrapper's IR name
      // uses the same qualified-name convention as the semantic analyzer so
      // function calls resolve correctly.
      {
        let simple_name = &variant.name.node;
        // Compute qualified name the same way define_function does
        let simple_qname = crate::semantic_analysis::QualifiedFunctionName::from_parameters(
          simple_name,
          &variant.fields,
        )
        .0;

        let wrapper_prev_func = self.builder.get_current_func();
        let wrapper_prev_block = self.builder.get_current_block();

        self._start_function(
          &simple_qname,
          variant_struct_type.clone(),
          Linkage::Internal,
        );
        self.push_scope();

        // Add the same parameters as the variant constructor
        let mut wrapper_args = Vec::new();
        for (field_idx, field) in variant.fields.iter().enumerate() {
          let field_ir_type = self.type_name_to_ir_type(&field.type_annotation);
          let is_text_field = matches!(&field_ir_type, IrType::Struct { name } if name == "text");
          let param_type = if is_text_field {
            IrType::ptr(IrType::struct_ref("text"))
          } else {
            field_ir_type.clone()
          };
          self.builder.add_param(&field.name.node, param_type, None);

          // Get the parameter value for forwarding
          if let Some(func) = self.builder.get_current_func()
            && let Some(fn_def) = self
              .builder
              .module()
              .functions
              .iter()
              .find(|f| f.id == func)
            && let Some(param) = fn_def.params.get(field_idx)
          {
            // A `text` parameter is a `ptr<text>` in both the wrapper and the
            // qualified constructor, so it is forwarded unchanged. Loading it here
            // passed a `text` value where the constructor expects the pointer, and
            // the constructor's own `load` then read garbage (T-044, T-022).
            wrapper_args.push(param.value_id);
          }
        }

        // Call the qualified constructor and return its result
        let ctor_result = self.builder.call_named(
          &qualified_ctor_name,
          wrapper_args,
          variant_struct_type.clone(),
        );
        self.builder.ret(ctor_result);

        self.pop_scope();
        self.builder.set_current_func(wrapper_prev_func);
        self.builder.set_current_block(wrapper_prev_block);
      }
    }

    // Generate per-variant enum-to-string debug helper functions
    self.generate_enum_to_string_helper(enum_name, &enum_def.variants);
    // Generate the dispatch function that reads the discriminant at runtime
    // and routes to the correct per-variant formatter (for debug output)
    self.generate_enum_dispatch_fmt(enum_name, &enum_def.variants);
    // Generate the name-only dispatch (for string embedding)
    self.generate_enum_name_dispatch(enum_name, &enum_def.variants);
  }

  /// Generate a helper function that converts an enum value to a debug string.
  ///
  /// For Phase 1, each variant is stored as a named struct `{Enum}__{Variant}`.
  /// The debug output extracts the variant name from the type pattern and formats
  /// the fields inline. This function generates a lookup helper for each variant
  /// that the debug code can call, taking the variant struct and returning a
  /// formatted Ptr(str).
  fn generate_enum_to_string_helper(
    &mut self,
    enum_name: &str,
    variants: &[crate::ast::definitions::EnumVariant],
  ) {
    for variant in variants {
      let variant_type_name = format!("{}__{}", enum_name, variant.name.node);
      let helper_name = format!("__lale_enum_fmt_{}", variant_type_name);

      // Save the current function context
      let prev_func = self.builder.get_current_func();
      let prev_block = self.builder.get_current_block();

      // Start the helper function: takes Ptr(variant_struct), returns text by value.
      self._start_function(&helper_name, IrType::struct_ref("text"), Linkage::Internal);
      self.push_scope();

      // Parameter: pointer to the variant struct value, then the six format
      // specification arguments (flags + five parameter values).
      let variant_struct_type = IrType::struct_ref(&variant_type_name);
      self
        .builder
        .add_param("val", IrType::ptr(variant_struct_type.clone()), None);
      for name in ["flags", "width", "places", "significant", "limit", "group"] {
        self.builder.add_param(name, IrType::U32, None);
      }

      let func_id = self.builder.get_current_func();
      let params: Vec<ValueId> = if let Some(func) = func_id
        && let Some(fn_def) = self
          .builder
          .module()
          .functions
          .iter()
          .find(|f| f.id == func)
      {
        fn_def.params.iter().map(|p| p.value_id).collect()
      } else {
        Vec::new()
      };
      if params.len() < 7 {
        self.pop_scope();
        self.builder.set_current_func(prev_func);
        self.builder.set_current_block(prev_block);
        continue;
      }
      let param_val = params[0];
      let spec = FormatSpecIr {
        flags: FormatFlagsIr::Value(params[1]),
        width: Some(params[2]),
        places: Some(params[3]),
        significant: Some(params[4]),
        limit: Some(params[5]),
        group: Some(params[6]),
      };

      // Load the variant struct from the pointer
      let variant_struct = self.builder.load(param_val, variant_struct_type.clone());

      // Build the formatted string with the spec parameters in force.
      let saved_spec = self.format_spec;
      self.format_spec = spec;
      let formatted = self.build_variant_format_string(
        &variant_type_name,
        &variant.name.node,
        &variant.fields,
        variant_struct,
      );
      self.format_spec = saved_spec;

      // Return the formatted string by value. Intermediate concat allocas and
      // their .ptr data are freed by the auto-free pass below.
      self.emit_auto_free();
      self.builder.ret(formatted);

      self.pop_scope();

      // Restore previous function context
      self.builder.set_current_func(prev_func);
      self.builder.set_current_block(prev_block);
    }
  }

  /// Generate a per-enum dispatch function that reads the discriminant at runtime
  /// and calls the appropriate per-variant formatter. Each branch returns directly.
  fn generate_enum_dispatch_fmt(
    &mut self,
    enum_name: &str,
    variants: &[crate::ast::definitions::EnumVariant],
  ) {
    let helper_name = format!("__lale_enum_fmt_{}", enum_name);

    // Save the current function context
    let prev_func = self.builder.get_current_func();
    let prev_block = self.builder.get_current_block();

    // Start dispatch function: takes a raw pointer, returns text by value.
    self._start_function(&helper_name, IrType::struct_ref("text"), Linkage::Internal);
    self.push_scope();

    // Parameters: raw pointer to the enum value, then the six format
    // specification arguments forwarded to the variant formatter.
    self.builder.add_param("enum_ptr", IrType::raw_ptr(), None);
    for name in ["flags", "width", "places", "significant", "limit", "group"] {
      self.builder.add_param(name, IrType::U32, None);
    }

    let params: Vec<ValueId> = {
      let func_id = self.builder.get_current_func();
      let mut values = Vec::new();
      if let Some(func) = func_id {
        for f in &self.builder.module().functions {
          if f.id == func {
            values = f.params.iter().map(|p| p.value_id).collect();
            break;
          }
        }
      }
      values
    };
    if params.len() < 7 {
      self.pop_scope();
      self.builder.set_current_func(prev_func);
      self.builder.set_current_block(prev_block);
      return;
    }
    let param_val = params[0];
    let forwarded: Vec<ValueId> = params.clone();

    // Read discriminant from field 0 (all variant structs share offset 0 for i64 discriminant).
    // Use the first variant's struct name for field layout lookup.
    let first_variant_name = format!("{}__{}", enum_name, variants[0].name.node);
    let disc_ptr = self
      .builder
      .get_field_ptr(param_val, &first_variant_name, 0u32);
    let disc_val = self.builder.load(disc_ptr, IrType::I64);

    // Build if-else chain: for each variant (except last), compare discriminant
    // and branch to the matching formatter or the next check. Last variant
    // has no comparison — it's the fallthrough.
    for (disc_idx, variant) in variants.iter().enumerate() {
      let variant_type_name = format!("{}__{}", enum_name, variant.name.node);
      let variant_fmt_name = format!("__lale_enum_fmt_{}", variant_type_name);
      let is_last = disc_idx == variants.len() - 1;

      if !is_last {
        let disc_const = self.builder.const_int(IrType::I64, disc_idx as i64);
        let cmp = self.builder.eq(disc_val, disc_const);
        let then_block = self.builder.create_block(format!("enum_fmt_{}", disc_idx));
        let else_block = self
          .builder
          .create_block(format!("enum_fmt_{}_next", disc_idx));
        self.builder.cond_br(cmp, then_block, else_block);

        // Then block: call variant formatter and return its result directly
        self.builder.position_at(then_block);
        let result = self.builder.call_named(
          &variant_fmt_name,
          forwarded.clone(),
          IrType::struct_ref("text"),
        );
        self.builder.ret(result);

        // Else block: continue to next comparison
        self.builder.position_at(else_block);
      } else {
        // Last variant: no comparison needed, call formatter and return
        let result = self.builder.call_named(
          &variant_fmt_name,
          forwarded.clone(),
          IrType::struct_ref("text"),
        );
        self.builder.ret(result);
      }
    }

    self.pop_scope();
    self.builder.set_current_func(prev_func);
    self.builder.set_current_block(prev_block);
  }

  /// Generate a per-enum name-only dispatch function that returns just the variant
  /// name (no field data). Used by string embedding `write "{enum_val}"`.
  fn generate_enum_name_dispatch(
    &mut self,
    enum_name: &str,
    variants: &[crate::ast::definitions::EnumVariant],
  ) {
    let helper_name = format!("__lale_enum_name_{}", enum_name);

    let prev_func = self.builder.get_current_func();
    let prev_block = self.builder.get_current_block();

    self._start_function(&helper_name, IrType::struct_ref("text"), Linkage::Internal);
    self.push_scope();

    self.builder.add_param("enum_ptr", IrType::raw_ptr(), None);

    let param_val = {
      let func_id = self.builder.get_current_func();
      let mut val = None;
      if let Some(func) = func_id {
        for f in &self.builder.module().functions {
          if f.id == func {
            if let Some(param) = f.params.first() {
              val = Some(param.value_id);
            }
            break;
          }
        }
      }
      match val {
        Some(v) => v,
        None => {
          self.pop_scope();
          self.builder.set_current_func(prev_func);
          self.builder.set_current_block(prev_block);
          return;
        }
      }
    };

    // Read discriminant from field 0
    let first_variant_name = format!("{}__{}", enum_name, variants[0].name.node);
    let disc_ptr = self
      .builder
      .get_field_ptr(param_val, &first_variant_name, 0u32);
    let disc_val = self.builder.load(disc_ptr, IrType::I64);

    for (disc_idx, variant) in variants.iter().enumerate() {
      let is_last = disc_idx == variants.len() - 1;

      if !is_last {
        let disc_const = self.builder.const_int(IrType::I64, disc_idx as i64);
        let cmp = self.builder.eq(disc_val, disc_const);
        let then_block = self.builder.create_block(format!("enum_name_{}", disc_idx));
        let else_block = self
          .builder
          .create_block(format!("enum_name_{}_next", disc_idx));
        self.builder.cond_br(cmp, then_block, else_block);

        self.builder.position_at(then_block);
        // Return just the variant name as a text value.
        let name_str = self.builder.const_string(&variant.name.node);
        self.builder.ret(name_str);

        self.builder.position_at(else_block);
      } else {
        let name_str = self.builder.const_string(&variant.name.node);
        self.builder.ret(name_str);
      }
    }

    self.pop_scope();
    self.builder.set_current_func(prev_func);
    self.builder.set_current_block(prev_block);
  }

  /// Build a formatted string for a single enum variant: `VariantName` or `VariantName(field0, field1, ...)`.
  /// variant_struct is the loaded struct value of the variant type.
  fn build_variant_format_string(
    &mut self,
    variant_type_name: &str,
    variant_name: &str,
    fields: &[crate::ast::definitions::Parameter],
    variant_struct: ValueId,
  ) -> ValueId {
    if fields.is_empty() {
      // Return the variant name as a text value (no alloca needed).
      return self.builder.const_string(variant_name);
    }

    // Build: name + "(" + field0 + ", " + field1 + ... + ")"
    let name_str = self.builder.const_string(variant_name);
    let name_alloc = self.builder.alloca(IrType::struct_ref("text"));
    self.builder.store(name_str, name_alloc);

    let open_paren = self.builder.const_string("(");
    let open_alloc = self.builder.alloca(IrType::struct_ref("text"));
    self.builder.store(open_paren, open_alloc);

    let mut result = self.builder.concat(name_alloc, open_alloc);

    for (idx, field) in fields.iter().enumerate() {
      if idx > 0 {
        let sep = self.builder.const_string(", ");
        let sep_alloc = self.builder.alloca(IrType::struct_ref("text"));
        self.builder.store(sep, sep_alloc);
        result = self.builder.concat(result, sep_alloc);
      }

      // Extract field value from variant struct (idx+1 skips discriminant field 0).
      // Use extract_field because variant_struct is an in-register value, not a pointer.
      let field_ir_type = self.type_name_to_ir_type(&field.type_annotation);
      let field_value = self.builder.extract_field(
        variant_struct,
        variant_type_name,
        (idx + 1) as u32,
        field_ir_type.clone(),
      );

      // Render the payload field by its own type: text/binary/byte fields are
      // quoted, numbers bare, nested composites keep their type wrapper.
      let field_str = self.format_value_piece(field_value, &field_ir_type, "", false, true);
      result = self.builder.concat(result, field_str);
    }

    // Add closing paren
    let close_paren = self.builder.const_string(")");
    let close_alloc = self.builder.alloca(IrType::struct_ref("text"));
    self.builder.store(close_paren, close_alloc);
    self.builder.concat(result, close_alloc)
  }

  /// Format an array (pointed to by `array_ptr`) as a bracketed, comma-separated
  /// list like `[1, 2, 3]`. Nested arrays are formatted recursively.
  fn format_array_value(&mut self, array_ptr: ValueId, array_type: &IrType) -> ValueId {
    let IrType::Array { element, size } = array_type else {
      // Callers pass array types, so this fallback should not be reached. It
      // exists to avoid producing garbage if it ever is.
      return self.value_to_text_ptr(array_ptr, array_type, false);
    };

    let elem_size = self.ir_type_size(element);

    let open = self.builder.const_string("[");
    let open_alloc = self.builder.alloca(IrType::struct_ref("text"));
    self.builder.store(open, open_alloc);
    let mut result = open_alloc;

    for i in 0..*size {
      if i > 0 {
        let sep = self.builder.const_string(", ");
        let sep_alloc = self.builder.alloca(IrType::struct_ref("text"));
        self.builder.store(sep, sep_alloc);
        result = self.builder.concat(result, sep_alloc);
      }

      let offset = self.builder.const_int(IrType::I64, (i as i64) * elem_size);
      let elem_ptr = self.builder.add(array_ptr, offset, IrType::raw_ptr());

      let elem_str = if let IrType::Array { .. } = element.as_ref() {
        self.format_array_value(elem_ptr, element.as_ref())
      } else {
        let elem_val = self.builder.load(elem_ptr, (**element).clone());
        self.format_array_element(elem_val, element.as_ref())
      };
      result = self.builder.concat(result, elem_str);
    }

    let close = self.builder.const_string("]");
    let close_alloc = self.builder.alloca(IrType::struct_ref("text"));
    self.builder.store(close, close_alloc);
    self.builder.concat(result, close_alloc)
  }

  /// Format a fixed-array **value** as `[a, b, c]`, nested by dimension.
  ///
  /// The complement of [`format_array_value`](Self::format_array_value), which
  /// reads an array through its address: an `inline` field read out of an
  /// rvalue struct lives in a register, so each element is extracted from the
  /// value instead (LDP-0003 §3.2.1). The extents are compile-time constants, so
  /// the sequence is unrolled; `cursor` carries the flat row-major position
  /// across the recursion.
  fn format_fixed_array_value(
    &mut self,
    value: ValueId,
    dims: &[i64],
    element: &IrType,
    cursor: &mut i64,
  ) -> ValueId {
    let open = self.builder.const_string("[");
    let open_alloc = self.builder.alloca(IrType::struct_ref("text"));
    self.builder.store(open, open_alloc);
    let mut result = open_alloc;

    // An array type always has at least one dimension; the recursion peels one
    // per level and only reaches the element at the innermost level.
    let extent = match dims.split_first() {
      Some((first, _)) => *first,
      None => ice!("fixed-array formatting requires at least one dimension"),
    };
    for i in 0..extent {
      if i > 0 {
        let sep = self.builder.const_string(", ");
        let sep_alloc = self.builder.alloca(IrType::struct_ref("text"));
        self.builder.store(sep, sep_alloc);
        result = self.builder.concat(result, sep_alloc);
      }
      let piece = if dims.len() > 1 {
        self.format_fixed_array_value(value, &dims[1..], element, cursor)
      } else {
        let index = self.builder.const_int(IrType::I64, *cursor);
        *cursor += 1;
        let elem_val = self
          .builder
          .extract_array_element(value, index, element.clone());
        self.format_array_element(elem_val, element)
      };
      result = self.builder.concat(result, piece);
    }

    let close = self.builder.const_string("]");
    let close_alloc = self.builder.alloca(IrType::struct_ref("text"));
    self.builder.store(close, close_alloc);
    self.builder.concat(result, close_alloc)
  }

  /// Format a dynamic array as plain `write` / embedding text (LDP-0003 §3.4):
  /// `[1, 2, 3]`, with nested brackets for a rectangular rank.
  ///
  /// The descriptor's extents are runtime values, so the elements are emitted by
  /// a real IR loop (counter slot, condition/body/exit blocks, back-edge) and
  /// each element is concatenated into an accumulator `text` slot. §3.4 is
  /// explicit for rank 1 (`[]` for empty, `[0]` for a one-element zero array);
  /// it is silent on nested rows, so a rectangular rank nests brackets exactly
  /// as the source literal that constructs it (`[[1, 2], [3, 4]]`).
  fn format_dynamic_array_value(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    rank: u64,
  ) -> ValueId {
    let (counts, strides) = self.dynamic_array_counts_and_strides(descriptor, rank);
    let accumulator = self.builder.alloca(IrType::struct_ref("text"));
    // Each dimension (including the outermost) writes its own brackets.
    let seed = self.builder.const_string("");
    self.builder.store(seed, accumulator);
    let zero = self.builder.const_int(IrType::I64, 0);
    self.emit_dynamic_array_dimension(
      descriptor,
      element,
      &counts,
      &strides,
      rank,
      0,
      zero,
      accumulator,
    );
    self.builder.load(accumulator, IrType::struct_ref("text"))
  }

  /// Format a dynamic array as §3.4's JSON debug value:
  /// `{"type": "i32", "unit": "", "dimensions": [3], "values": [1, 2, 3]}`.
  ///
  /// The type and unit appear once for the whole array, and `values` is the flat
  /// row-major element list, so `dimensions` alone distinguishes shapes (for
  /// example `[3, 0]` with `"values": []`).
  fn format_dynamic_array_json(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    rank: u64,
    unit: &str,
  ) -> ValueId {
    let (counts, _strides) = self.dynamic_array_counts_and_strides(descriptor, rank);
    let accumulator = self.builder.alloca(IrType::struct_ref("text"));
    let open = self.builder.const_string("{");
    self.builder.store(open, accumulator);

    let type_label = self.builder.const_string("\"type\": \"");
    self.concat_into(accumulator, type_label);
    // The element type is stated once for the whole array. A jagged element is
    // itself an array, so its source spelling (`array of i32`) is the truthful
    // label; the flat spelling `array` would lose the element type.
    let element_type_name = if matches!(element, IrType::DynamicArray { .. }) {
      self.ir_type_to_source_spelling(element)
    } else {
      self.ir_type_to_type_name_string(element)
    };
    let element_type_val = self.builder.const_string(element_type_name);
    self.concat_into(accumulator, element_type_val);
    if unit.is_empty() {
      let dimensions_open = self.builder.const_string("\", \"dimensions\": [");
      self.concat_into(accumulator, dimensions_open);
    } else {
      let unit_label = self.builder.const_string("\", \"unit\": \"");
      self.concat_into(accumulator, unit_label);
      let unit_val = self.builder.const_string(Self::bare_unit_text(unit));
      self.concat_into(accumulator, unit_val);
      let dimensions_open = self.builder.const_string("\", \"dimensions\": [");
      self.concat_into(accumulator, dimensions_open);
    }
    for (dimension, count) in counts.iter().enumerate() {
      if dimension > 0 {
        let separator = self.builder.const_string(", ");
        self.concat_into(accumulator, separator);
      }
      let saved_spec = self.format_spec;
      self.format_spec = FormatSpecIr::default_spec();
      let text = self.value_to_text_ptr(*count, &IrType::I64, false);
      self.format_spec = saved_spec;
      self.concat_into(accumulator, text);
    }
    let values_open = self.builder.const_string("], \"values\": [");
    self.concat_into(accumulator, values_open);
    self.emit_flat_dynamic_array_values(descriptor, element, &counts, accumulator);
    let close = self.builder.const_string("]}");
    self.concat_into(accumulator, close);
    self.builder.load(accumulator, IrType::struct_ref("text"))
  }

  /// Load a dynamic array's per-dimension extents and their row-major strides.
  ///
  /// Both are runtime `i64` values read from the descriptor (`count` at rank 1,
  /// `count_i` for a rectangular rank). The stride of dimension `i` is the
  /// product of the extents after it, so a flat index is
  /// `sum((index_i - 1) * stride_i)`.
  fn dynamic_array_counts_and_strides(
    &mut self,
    descriptor: ValueId,
    rank: u64,
  ) -> (Vec<ValueId>, Vec<ValueId>) {
    let fields = match crate::ir::dynamic_array_descriptor_fields(rank) {
      Some(fields) => fields,
      None => ice!("dynamic array has no descriptor layout for rank {rank}"),
    };
    let mut counts = Vec::with_capacity(rank as usize);
    for dimension in 1..=rank {
      let field_name = if rank == 1 {
        "count".to_string()
      } else {
        format!("count_{dimension}")
      };
      let offset = match fields.iter().find(|field| field.name == field_name) {
        Some(field) => field.offset,
        None => ice!("dynamic-array descriptor for rank {rank} has no '{field_name}' field"),
      };
      let address = self.add_descriptor_offset(descriptor, offset);
      let word = self.builder.load(address, IrType::U64);
      counts.push(self.builder.bitcast(word, IrType::I64));
    }
    let mut strides = vec![self.builder.const_int(IrType::I64, 1); rank as usize];
    for dimension in (0..rank as usize).rev() {
      if dimension + 1 < rank as usize {
        strides[dimension] =
          self
            .builder
            .mul(strides[dimension + 1], counts[dimension + 1], IrType::I64);
      }
    }
    (counts, strides)
  }

  /// Emit one dimension of the plain array format into `accumulator`.
  ///
  /// Each level writes its own brackets and loops over its extent; a deeper
  /// dimension recurses with the flat element index of its first element. A
  /// zero extent therefore renders as `[]` without allocating or looping.
  #[allow(clippy::too_many_arguments)] // the recursive emitter needs the shared descriptor, type, extents, and accumulator
  fn emit_dynamic_array_dimension(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    counts: &[ValueId],
    strides: &[ValueId],
    rank: u64,
    dimension: u64,
    base: ValueId,
    accumulator: ValueId,
  ) {
    let open = self.builder.const_string("[");
    self.concat_into(accumulator, open);

    let count = counts[dimension as usize];
    let counter = self.builder.alloca(IrType::I64);
    let one = self.builder.const_int(IrType::I64, 1);
    self.builder.store(one, counter);

    let condition = self
      .builder
      .create_block(format!("format.array.{dimension}.cond"));
    let body = self
      .builder
      .create_block(format!("format.array.{dimension}.body"));
    let separator_block = self
      .builder
      .create_block(format!("format.array.{dimension}.sep"));
    let element_block = self
      .builder
      .create_block(format!("format.array.{dimension}.element"));
    let exit = self
      .builder
      .create_block(format!("format.array.{dimension}.exit"));
    self.builder.br(condition);

    self.builder.position_at(condition);
    let index = self.builder.load(counter, IrType::I64);
    let more = self.builder.le(index, count);
    self.builder.cond_br(more, body, exit);

    self.builder.position_at(body);
    let index = self.builder.load(counter, IrType::I64);
    let one = self.builder.const_int(IrType::I64, 1);
    let after_first = self.builder.gt(index, one);
    self
      .builder
      .cond_br(after_first, separator_block, element_block);

    self.builder.position_at(separator_block);
    let separator = self.builder.const_string(", ");
    self.concat_into(accumulator, separator);
    self.builder.br(element_block);

    self.builder.position_at(element_block);
    let index = self.builder.load(counter, IrType::I64);
    let one = self.builder.const_int(IrType::I64, 1);
    let zero_based = self.builder.sub(index, one, IrType::I64);
    if dimension + 1 == rank {
      let flat_index = self.builder.add(base, zero_based, IrType::I64);
      // A nested array element is a descriptor stored in this array's payload,
      // so it is formatted from its address, recursively, exactly like the
      // literal that constructed it (`[[1, 2], [3]]`, LDP-0003 §2.1.7/§3.4).
      let text = if let IrType::DynamicArray {
        element: inner,
        rank: inner_rank,
      } = element
      {
        let address = self.dynamic_array_flat_element_address(descriptor, element, flat_index);
        self.format_dynamic_array_value(address, inner, *inner_rank)
      } else {
        let value = self.load_flat_dynamic_array_element(descriptor, element, flat_index);
        self.format_array_element(value, element)
      };
      self.concat_into(accumulator, text);
    } else {
      let stride = strides[dimension as usize];
      let step = self.builder.mul(zero_based, stride, IrType::I64);
      let child_base = self.builder.add(base, step, IrType::I64);
      self.emit_dynamic_array_dimension(
        descriptor,
        element,
        counts,
        strides,
        rank,
        dimension + 1,
        child_base,
        accumulator,
      );
    }
    let index = self.builder.load(counter, IrType::I64);
    let one = self.builder.const_int(IrType::I64, 1);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, counter);
    self.builder.br(condition);

    self.builder.position_at(exit);
    let close = self.builder.const_string("]");
    self.concat_into(accumulator, close);
  }

  /// Emit the flat row-major values of a dynamic array into `accumulator`.
  ///
  /// Used by the debug form's `values` list. Element text that is not already
  /// JSON-safe (a character or a vector, for example) is wrapped in double
  /// quotes, so the value list stays valid JSON.
  fn emit_flat_dynamic_array_values(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    counts: &[ValueId],
    accumulator: ValueId,
  ) {
    let mut total = self.builder.const_int(IrType::I64, 1);
    for count in counts {
      total = self.builder.mul(total, *count, IrType::I64);
    }

    let counter = self.builder.alloca(IrType::I64);
    let one = self.builder.const_int(IrType::I64, 1);
    self.builder.store(one, counter);

    let condition = self.builder.create_block("format.values.cond");
    let body = self.builder.create_block("format.values.body");
    let separator_block = self.builder.create_block("format.values.sep");
    let element_block = self.builder.create_block("format.values.element");
    let exit = self.builder.create_block("format.values.exit");
    self.builder.br(condition);

    self.builder.position_at(condition);
    let index = self.builder.load(counter, IrType::I64);
    let more = self.builder.le(index, total);
    self.builder.cond_br(more, body, exit);

    self.builder.position_at(body);
    let index = self.builder.load(counter, IrType::I64);
    let one = self.builder.const_int(IrType::I64, 1);
    let after_first = self.builder.gt(index, one);
    self
      .builder
      .cond_br(after_first, separator_block, element_block);

    self.builder.position_at(separator_block);
    let separator = self.builder.const_string(", ");
    self.concat_into(accumulator, separator);
    self.builder.br(element_block);

    self.builder.position_at(element_block);
    let index = self.builder.load(counter, IrType::I64);
    let one = self.builder.const_int(IrType::I64, 1);
    let flat_index = self.builder.sub(index, one, IrType::I64);
    if let IrType::DynamicArray {
      element: inner,
      rank: inner_rank,
    } = element
    {
      // A jagged element is a nested descriptor in this array's payload; its
      // value list nests one more JSON array (§3.4 is silent on jagged shapes,
      // so the nesting mirrors the source literal).
      let address = self.dynamic_array_flat_element_address(descriptor, element, flat_index);
      let open = self.builder.const_string("[");
      self.concat_into(accumulator, open);
      let (inner_counts, _) = self.dynamic_array_counts_and_strides(address, *inner_rank);
      self.emit_flat_dynamic_array_values(address, inner, &inner_counts, accumulator);
      let close = self.builder.const_string("]");
      self.concat_into(accumulator, close);
    } else {
      let value = self.load_flat_dynamic_array_element(descriptor, element, flat_index);
      let quote = matches!(element, IrType::Char)
        || matches!(element, IrType::Struct { name } if name == "text");
      if quote {
        let open_quote = self.builder.const_string("\"");
        self.concat_into(accumulator, open_quote);
      }
      let text = self.format_array_element(value, element);
      self.concat_into(accumulator, text);
      if quote {
        let close_quote = self.builder.const_string("\"");
        self.concat_into(accumulator, close_quote);
      }
    }
    let index = self.builder.load(counter, IrType::I64);
    let one = self.builder.const_int(IrType::I64, 1);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, counter);
    self.builder.br(condition);

    self.builder.position_at(exit);
  }

  /// The address of the flat element at `flat_index` (0-based).
  fn dynamic_array_flat_element_address(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    flat_index: ValueId,
  ) -> ValueId {
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot format a dynamic array of '{element}': the element size is not positive");
    }
    let size = self.builder.const_int(IrType::I64, element_size);
    let byte_offset = self.builder.mul(flat_index, size, IrType::I64);
    let payload_address = self.add_descriptor_offset(descriptor, 0);
    let payload = self.builder.load(payload_address, IrType::raw_ptr());
    self.builder.add(payload, byte_offset, IrType::raw_ptr())
  }

  /// The address of the flat element at `flat_index` (0-based).
  fn load_flat_dynamic_array_element(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    flat_index: ValueId,
  ) -> ValueId {
    let address = self.dynamic_array_flat_element_address(descriptor, element, flat_index);
    self.builder.load(address, element.clone())
  }

  /// Render one element of a dynamic array as text.
  ///
  /// A pointer element is rendered as its address (a pointer has no textual
  /// form of its own; scalar `write` does not accept one either). Every other
  /// supported scalar is handled by `value_to_text_ptr`, so an element renders
  /// exactly as the same value does on its own.
  fn format_array_element(&mut self, value: ValueId, element: &IrType) -> ValueId {
    if matches!(element, IrType::Ptr(_)) {
      return self.call_format_pointer(value);
    }
    let content = self.value_to_text_ptr(value, element, false);
    let quoted_type = matches!(element, IrType::Byte)
      || matches!(element, IrType::Struct { name } if name == "binary");
    if quoted_type {
      let content = self.as_text_value(content);
      if matches!(element, IrType::Byte) {
        self.quote_plain_text(content)
      } else {
        self.quote_text_unless_summary(content)
      }
    } else {
      content
    }
  }

  /// Append `part` to the text held in `accumulator`.
  ///
  /// `Concat` consumes its operands' data (it frees what they own), so the
  /// previous accumulator text and the part's text are released as the new
  /// string is built.
  fn concat_into(&mut self, accumulator: ValueId, part: ValueId) {
    let current = self.builder.load(accumulator, IrType::struct_ref("text"));
    let combined = self.builder.concat(current, part);
    self.builder.store(combined, accumulator);
  }

  /// Normalise a formatter result (an in-register `text` value or a pointer to
  /// one stored in a temporary slot) into an in-register `text` value.
  fn as_text_value(&mut self, value: ValueId) -> ValueId {
    match self.get_value_type(value) {
      IrType::Struct { ref name } if name == "text" => value,
      IrType::Ptr(inner) if matches!(inner.as_ref(), IrType::Struct { name } if name == "text") => {
        self.builder.load(value, IrType::struct_ref("text"))
      }
      _ => value,
    }
  }

  /// Escape and wrap a formatted text content value in double quotes, returning
  /// fresh owned text. The incoming content allocation is released.
  fn format_quoted_text_copy(&mut self, value: ValueId) -> ValueId {
    let escaped = self.escape_text_field_value(value);
    self.emit_register_text_destroy(value, &IrType::struct_ref("text"));
    let open = self.builder.const_string("\"");
    let close = self.builder.const_string("\"");
    let with_open = self.builder.concat(open, escaped);
    self.builder.concat(with_open, close)
  }

  /// Wrap already-safe rendered text (hex digits, an address) in double quotes.
  /// Concatenation consumes the content allocation.
  fn quote_plain_text(&mut self, value: ValueId) -> ValueId {
    let open = self.builder.const_string("\"");
    let close = self.builder.const_string("\"");
    let with_open = self.builder.concat(open, value);
    self.builder.concat(with_open, close)
  }

  /// Whether a type's limit applies to an optional's absent `nothing` text.
  /// `limit` is statically applicable only for `text` or `binary` payloads
  /// (recursively through optional/reference wrappers).
  fn ir_type_accepts_limit(ty: &IrType) -> bool {
    match ty {
      IrType::Struct { name } if name == "text" || name == "binary" => true,
      IrType::Optional(inner) => Self::ir_type_accepts_limit(inner),
      IrType::Reference { target } => Self::ir_type_accepts_limit(target),
      _ => false,
    }
  }

  /// Wrap a formatted value in the debug field object
  /// `{"value": ..., "type": "T", "unit": "U"}`. The unit key is omitted
  /// when `unit` is empty (T-059).
  fn wrap_debug_value(&mut self, value: ValueId, type_name: &str, unit: &str) -> ValueId {
    let open = self.builder.const_string("{\"value\": ");
    let bold_on = self.builder.const_string(self.a_bold());
    let bold_off = self.builder.const_string(self.a_rst_bold());
    let type_label = self
      .builder
      .const_string(format!(", \"type\": \"{type_name}\""));
    let unit_part = if unit.is_empty() {
      String::new()
    } else {
      format!(", \"unit\": \"{unit}\"")
    };
    let unit_label = self.builder.const_string(unit_part);
    let close = self.builder.const_string("}");
    let result = self.builder.concat(open, bold_on);
    let result = self.builder.concat(result, value);
    let result = self.builder.concat(result, bold_off);
    let result = self.builder.concat(result, type_label);
    let result = self.builder.concat(result, unit_label);
    self.builder.concat(result, close)
  }

  /// Format a value for composite or lexicon output as fresh owned `text`.
  ///
  /// In `write` mode (`include_types = false`) the result is values-only and
  /// text is quoted when `quote_text` is set. In `debug` mode the result carries
  /// the `"value"`/`"type"`/`"unit"` wrapper for scalars, while composite
  /// values keep their own typed shape (T-059).
  fn format_value_piece(
    &mut self,
    value: ValueId,
    ty: &IrType,
    unit: &str,
    include_types: bool,
    quote_text: bool,
  ) -> ValueId {
    let bare_unit = Self::bare_unit_text(unit);
    match ty {
      IrType::Struct { name } if name == "text" => {
        let content = self.call_format_text_value(value);
        let text = if quote_text {
          self.format_quoted_text_copy(content)
        } else {
          content
        };
        let text = self.as_text_value(text);
        if include_types {
          self.wrap_debug_value(text, "text", &bare_unit)
        } else {
          text
        }
      }
      IrType::Struct { name } if name == "binary" => {
        let content = self.call_format_binary_value(value);
        let text = if quote_text || include_types {
          self.quote_text_unless_summary(content)
        } else {
          content
        };
        let text = self.as_text_value(text);
        if include_types {
          self.wrap_debug_value(text, "binary", &bare_unit)
        } else {
          text
        }
      }
      IrType::Byte => {
        let content = self.call_format_byte(value);
        let text = if quote_text || include_types {
          self.quote_plain_text(content)
        } else {
          content
        };
        if include_types {
          self.wrap_debug_value(text, "byte", &bare_unit)
        } else {
          text
        }
      }
      IrType::Ptr(inner) if matches!(inner.as_ref(), IrType::Struct { name } if name == "text") => {
        let loaded = self.builder.load(value, IrType::struct_ref("text"));
        self.format_value_piece(
          loaded,
          &IrType::struct_ref("text"),
          unit,
          include_types,
          quote_text,
        )
      }
      IrType::Ptr(_) => {
        let content = self.call_format_pointer(value);
        let text = if quote_text || include_types {
          self.quote_plain_text(content)
        } else {
          content
        };
        if include_types {
          self.wrap_debug_value(text, "pointer", &bare_unit)
        } else {
          text
        }
      }
      IrType::Struct { name } if self.enum_types.contains(name) || name.contains("__") => {
        let enum_alloc = self.builder.alloca(ty.clone());
        self.builder.store(value, enum_alloc);
        let dispatch_name = format!("__lale_enum_fmt_{}", name);
        let formatted = self.enum_format_call(&dispatch_name, enum_alloc);
        if include_types {
          self.wrap_debug_value(formatted, &self.ir_type_to_type_name_string(ty), &bare_unit)
        } else {
          formatted
        }
      }
      IrType::Struct { name } if self.type_layouts.contains_key(name) && name != "text" => {
        self.generate_struct_json(value, name, include_types)
      }
      IrType::Lexicon { key, value: inner } => {
        let container = self.lexicon_container_pointer(value, ty);
        self.format_lexicon_value(container, key, inner, "", include_types)
      }
      IrType::DynamicArray { element, rank } => {
        let address = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
          value
        } else {
          let slot = self.builder.alloca(ty.clone());
          self.builder.store(value, slot);
          slot
        };
        if include_types {
          self.format_dynamic_array_json(address, element, *rank, &bare_unit)
        } else {
          self.format_dynamic_array_value(address, element, *rank)
        }
      }
      IrType::Array { .. } => {
        let dims = Self::array_dimensions_from_ir_type(ty);
        let element = Self::innermost_array_element(ty);
        let mut cursor = 0i64;
        let formatted = self.format_fixed_array_value(value, &dims, &element, &mut cursor);
        if include_types {
          self.wrap_debug_value(formatted, &self.ir_type_to_type_name_string(ty), &bare_unit)
        } else {
          formatted
        }
      }
      IrType::Optional(inner) => {
        let result = self.builder.alloca(IrType::struct_ref("text"));
        let struct_name = self.ensure_optional_struct(inner);
        let present = self
          .builder
          .extract_field(value, &struct_name, 0, IrType::Bool);
        let present_block = self.builder.create_block("fmt.optional.present");
        let absent_block = self.builder.create_block("fmt.optional.absent");
        let done = self.builder.create_block("fmt.optional.done");
        self.builder.cond_br(present, present_block, absent_block);
        self.builder.position_at(present_block);
        let payload = self
          .builder
          .extract_field(value, &struct_name, 1, (**inner).clone());
        let inner_text = self.format_value_piece(payload, inner, &bare_unit, false, quote_text);
        let inner_text = self.as_text_value(inner_text);
        self.builder.store(inner_text, result);
        self.builder.br(done);
        self.builder.position_at(absent_block);
        let saved_spec = self.format_spec;
        if !Self::ir_type_accepts_limit(inner) {
          let mut masked = saved_spec;
          match masked.flags {
            FormatFlagsIr::Const(flags) => {
              masked.flags = FormatFlagsIr::Const(flags & !HAS_LIMIT_BIT);
              masked.limit = None;
            }
            FormatFlagsIr::Value(flags) => {
              let mask = self
                .builder
                .const_uint(IrType::U32, (!HAS_LIMIT_BIT) as u64);
              masked.flags = FormatFlagsIr::Value(self.builder.bit_and(flags, mask, IrType::U32));
            }
          }
          self.format_spec = masked;
        }
        // The absent text `nothing` is not a binary representation: clear the
        // summary marker so its default alignment is text's left alignment.
        let mut absent_spec = self.format_spec;
        match absent_spec.flags {
          FormatFlagsIr::Const(flags) => {
            absent_spec.flags = FormatFlagsIr::Const(flags & !SUMMARY_BIT);
          }
          FormatFlagsIr::Value(flags) => {
            let mask = self.builder.const_uint(IrType::U32, (!SUMMARY_BIT) as u64);
            absent_spec.flags =
              FormatFlagsIr::Value(self.builder.bit_and(flags, mask, IrType::U32));
          }
        }
        self.format_spec = absent_spec;
        let absent_const = self.builder.const_string("nothing");
        let absent = self.call_format_text_value(absent_const);
        self.format_spec = saved_spec;
        self.builder.store(absent, result);
        self.builder.br(done);
        self.builder.position_at(done);
        let text = self.builder.load(result, IrType::struct_ref("text"));
        if include_types {
          let type_name = format!("{}?", self.ir_type_to_type_name_string(inner));
          self.wrap_debug_value(text, &type_name, &bare_unit)
        } else {
          text
        }
      }
      IrType::Reference { target } => {
        let loaded = self.load_reference_target(value, target.as_ref());
        self.format_value_piece(loaded, target, &bare_unit, include_types, quote_text)
      }
      IrType::Void => self.builder.const_string("nothing"),
      _ => {
        let text = self.value_to_text_ptr(value, ty, false);
        let text = self.as_text_value(text);
        if include_types {
          let type_name = self.ir_type_to_type_name_string(ty);
          self.wrap_debug_value(text, &type_name, &bare_unit)
        } else {
          text
        }
      }
    }
  }

  /// Destroy the deep copies `LexiconEntryAt` returns for one traversal slot.
  fn emit_entry_temp_destroy(&mut self, value: ValueId, ty: &IrType) {
    if self.type_owns_dynamic_array(ty) {
      self.emit_register_value_destroy(value, ty);
    }
    if self.type_owns_heap_data(ty) {
      self.emit_register_text_destroy(value, ty);
    }
  }

  /// Format a lexicon descriptor as the agreed non-JSON shape:
  /// text-keyed entries use `"key": value`; a non-text key uses the pair form
  /// `key => value`; empty lexicons print `{}`. Entries appear in insertion
  /// order and dead slots are skipped (T-059, LDP-0005 §3.5).
  fn format_lexicon_value(
    &mut self,
    container: ValueId,
    key_ty: &IrType,
    value_ty: &IrType,
    value_unit: &str,
    include_types: bool,
  ) -> ValueId {
    let key_ty = key_ty.clone();
    let value_ty = value_ty.clone();
    let accumulator = self.builder.alloca(IrType::struct_ref("text"));
    let open = if include_types {
      format!("{}{{", self.a_rst_bold())
    } else {
      "{".to_string()
    };
    let seed = self.builder.const_string(open);
    self.builder.store(seed, accumulator);

    let used = self.builder.lexicon_slot_count(container);
    let zero = self.builder.const_uint(IrType::U64, 0);
    let one = self.builder.const_uint(IrType::U64, 1);
    let slot_alloc = self.builder.alloca(IrType::U64);
    self.builder.store(zero, slot_alloc);
    let first_alloc = self.builder.alloca(IrType::Bool);
    let initial_first = self.builder.const_bool(true);
    self.builder.store(initial_first, first_alloc);

    let header = self.builder.create_block("lexfmt.header");
    let body = self.builder.create_block("lexfmt.body");
    let alive = self.builder.create_block("lexfmt.alive");
    let first = self.builder.create_block("lexfmt.first");
    let separator = self.builder.create_block("lexfmt.separator");
    let entry_block = self.builder.create_block("lexfmt.entry");
    let next = self.builder.create_block("lexfmt.next");
    let increment = self.builder.create_block("lexfmt.increment");
    let exit = self.builder.create_block("lexfmt.exit");

    self.builder.br(header);
    self.builder.position_at(header);
    let slot = self.builder.load(slot_alloc, IrType::U64);
    let more = self.builder.lt(slot, used);
    self.builder.cond_br(more, body, exit);

    self.builder.position_at(body);
    let entry = self
      .builder
      .lexicon_entry_at(container, slot, value_ty.clone());
    let is_alive = self
      .builder
      .extract_field(entry, "lexicon_entry", 0, IrType::Bool);
    self.builder.cond_br(is_alive, alive, next);

    self.builder.position_at(alive);
    let key = self
      .builder
      .extract_field(entry, "lexicon_entry", 1, key_ty.clone());
    let value = self
      .builder
      .extract_field(entry, "lexicon_entry", 2, value_ty.clone());
    let is_first = self.builder.load(first_alloc, IrType::Bool);
    self.builder.cond_br(is_first, first, separator);

    self.builder.position_at(first);
    let not_first = self.builder.const_bool(false);
    self.builder.store(not_first, first_alloc);
    self.builder.br(entry_block);

    self.builder.position_at(separator);
    let sep = self.builder.const_string(", ");
    self.concat_into(accumulator, sep);
    self.builder.br(entry_block);

    self.builder.position_at(entry_block);
    let key_is_text = matches!(&key_ty, IrType::Struct { name } if name == "text");
    if key_is_text {
      let quote_open = self.builder.const_string("\"");
      self.concat_into(accumulator, quote_open);
      let escaped_key = self.escape_text_field_value(key);
      self.concat_into(accumulator, escaped_key);
      let key_close = self.builder.const_string("\": ");
      self.concat_into(accumulator, key_close);
    } else {
      let key_text = self.format_value_piece(key, &key_ty, "", false, false);
      let key_text = self.as_text_value(key_text);
      self.concat_into(accumulator, key_text);
      let arrow = self.builder.const_string(" => ");
      self.concat_into(accumulator, arrow);
    }
    let value_text = self.format_value_piece(value, &value_ty, value_unit, include_types, true);
    let value_text = self.as_text_value(value_text);
    self.concat_into(accumulator, value_text);
    self.emit_entry_temp_destroy(key, &key_ty);
    self.emit_entry_temp_destroy(value, &value_ty);
    self.builder.br(increment);

    self.builder.position_at(next);
    self.builder.br(increment);

    self.builder.position_at(increment);
    let current = self.builder.load(slot_alloc, IrType::U64);
    let following = self.builder.add(current, one, IrType::U64);
    self.builder.store(following, slot_alloc);
    self.builder.br(header);

    self.builder.position_at(exit);
    let close = self.builder.const_string("}");
    self.concat_into(accumulator, close);
    self.builder.load(accumulator, IrType::struct_ref("text"))
  }

  /// Generate a JSON representation of a struct value.
  /// Used for both debug output and string embedding.
  /// `include_types`: if true, adds "type" annotation per field (for debug).
  fn generate_struct_json(
    &mut self,
    struct_value: ValueId,
    type_name: &str,
    include_types: bool,
  ) -> ValueId {
    let layout = match self.type_layouts.get(type_name) {
      Some(l) => l.clone(),
      None => ice!(
        "generate_struct_json: missing type layout for '{}'",
        type_name
      ),
    };

    // Correct documented shape: `{"TypeName": {"field": value, ...}}` for
    // `write` and `{"TypeName": {"field": {"value": ..., "type": ...}}}`
    // for `debug` (T-059).
    let accumulator = self.builder.alloca(IrType::struct_ref("text"));
    let open_str = if include_types {
      format!("{}{{\"{}\": {{", self.a_rst_bold(), type_name)
    } else {
      format!("{{\"{}\": {{", type_name)
    };
    let open = self.builder.const_string(open_str);
    self.builder.store(open, accumulator);

    for (idx, ((field_name, field_type), field_unit)) in layout
      .field_names
      .iter()
      .zip(layout.field_types.iter())
      .zip(layout.field_units.iter())
      .enumerate()
    {
      if idx > 0 {
        let separator = self.builder.const_string(", ");
        self.concat_into(accumulator, separator);
      }
      let field_label = self.builder.const_string(format!("\"{}\": ", field_name));
      self.concat_into(accumulator, field_label);

      let field_value =
        self
          .builder
          .extract_field(struct_value, type_name, idx as u32, field_type.clone());
      let unit = match field_unit {
        Some(raw) => Self::bare_unit_text(raw),
        None => String::new(),
      };

      // A nested user struct keeps its own typed shape; in debug the outer
      // field wrapper adds its value/type metadata.
      let formatted = if include_types
        && let IrType::Struct { name } = field_type
        && self.type_layouts.contains_key(name)
        && name != "text"
        && name != "binary"
        && !self.enum_types.contains(name)
      {
        let inner = self.generate_struct_json(field_value, name, true);
        self.wrap_debug_value(inner, name, &unit)
      } else {
        self.format_value_piece(field_value, field_type, &unit, include_types, true)
      };
      let formatted = self.as_text_value(formatted);
      self.concat_into(accumulator, formatted);
    }

    let close = self.builder.const_string("}}");
    self.concat_into(accumulator, close);
    self.builder.load(accumulator, IrType::struct_ref("text"))
  }

  /// Convert an IR value to a Ptr(str) for string concatenation.
  /// `include_types`: if true, adds type annotation for composite fields (debug mode).
  fn value_to_text_ptr(
    &mut self,
    value: ValueId,
    value_type: &IrType,
    include_types: bool,
  ) -> ValueId {
    match value_type {
      IrType::Struct { name } if name == "text" => self.call_format_text_value(value),
      IrType::Struct { name } if name == "binary" => self.call_format_binary_value(value),
      IrType::Lexicon { key, value: inner } => {
        let container = self.lexicon_container_pointer(value, value_type);
        self.format_lexicon_value(container, key, inner, "", include_types)
      }
      IrType::Optional(_) => self.format_value_piece(value, value_type, "", include_types, false),
      IrType::Ptr(inner) if matches!(inner.as_ref(), IrType::Struct { name } if name == "text") => {
        let loaded = self.builder.load(value, IrType::struct_ref("text"));
        self.call_format_text_value(loaded)
      }
      IrType::Ptr(_) => self.call_format_pointer(value),
      IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64 => {
        self.call_format_int(value, value_type)
      }
      IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64 => {
        self.call_format_int(value, value_type)
      }
      IrType::F16 | IrType::F32 | IrType::F64 => self.call_format_float(value, value_type),
      IrType::Bool => self.call_format_bool(value),
      // A fixed array's value form is flat and in-register, so it is rendered by
      // extracting each element rather than through a pointer
      // (LDP-0003 §3.2.1).
      IrType::Array { .. } => {
        let dims = Self::array_dimensions_from_ir_type(value_type);
        let element = Self::innermost_array_element(value_type);
        let mut cursor = 0i64;
        self.format_fixed_array_value(value, &dims, &element, &mut cursor)
      }
      // A dynamic array renders from its descriptor; the extents are runtime
      // facts, so a loop walks the payload (LDP-0003 §3.4). The value may be a
      // descriptor or its address (an enum payload field is a register value, a
      // variable is an address).
      IrType::DynamicArray { element, rank } => {
        let address = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
          value
        } else {
          let slot = self.builder.alloca(value_type.clone());
          self.builder.store(value, slot);
          slot
        };
        let text = self.format_dynamic_array_value(address, element, *rank);
        let alloc = self.builder.alloca(IrType::struct_ref("text"));
        self.builder.store(text, alloc);
        alloc
      }
      IrType::Char => self.call_format_char(value, value_type),
      IrType::Byte => self.call_format_byte(value),
      IrType::Struct { name } if self.enum_types.contains(name) => {
        // Enum value — call the enum formatter (returns text by value).
        let enum_alloc = self.builder.alloca(value_type.clone());
        self.builder.store(value, enum_alloc);
        let dispatch_name = format!("__lale_enum_fmt_{}", name);
        self.enum_format_call(&dispatch_name, enum_alloc)
      }
      // A reference renders as its target. An enum variant field may hold a
      // reference, and the variant formatter passes the field type here
      // directly; `format_value_piece` owns the reference read-through.
      IrType::Reference { .. } => {
        self.format_value_piece(value, value_type, "", include_types, false)
      }
      _ => {
        // Composite type: generate JSON representation
        if let IrType::Struct { name } = value_type
          && self.type_layouts.contains_key(name)
          && name != "text"
        {
          return self.generate_struct_json(value, name, include_types);
        }
        ice!(
          "unsupported composite value type in formatting: {:?}",
          value_type
        )
      }
    }
  }

  /// True when a variable of this type takes its initial value from an array
  /// literal written straight into its destination slot, instead of being
  /// generated as a temporary value (see `try_generate_var_def`).
  ///
  /// An optional dynamic array is included: its literal is built at the inner
  /// array type and then wrapped (LDP-0003 §2.1.8, Annex B).
  fn is_array_literal_target(ty: &IrType) -> bool {
    match ty {
      IrType::DynamicArray { .. } => true,
      IrType::Optional(inner) => matches!(inner.as_ref(), IrType::DynamicArray { .. }),
      _ => false,
    }
  }

  /// Initialize a dynamic array's descriptor and payload from a literal.
  ///
  /// `allocation` is the descriptor's storage: `ptr` at offset 0, `rank` at 8,
  /// then one `count_i` word per dimension from offset 16 (LDP-0003 §4.2.4,
  /// ABI §3.2). Rank 1 additionally carries `capacity`; a rectangular rank has
  /// no capacity because it is always compact. The payload holds
  /// `product(count_i)` element slots in row-major order, and a zero extent in
  /// any dimension produces a null `ptr` with no payload allocation (the
  /// zero-product rule).
  fn initialize_dynamic_array_from_literal(
    &mut self,
    allocation: ValueId,
    element: &IrType,
    rank: u64,
    arr_lit: &ArrayLiteral,
    outer: &[CopyCleanup],
    stack_payload: Option<ValueId>,
  ) -> CompileResult<()> {
    // The new `[fill N elements with v]` form states its own count and fills a
    // rank-1 array (LDP-0003 §4.2.13).
    if let (Some(count_expr), Some(value_expr)) = (&arr_lit.fill_count, &arr_lit.fill) {
      if rank != 1 {
        return Err(CompileError::Generic(
          "fill initialises a rank-1 array; a multi-dimensional array needs a nested list"
            .to_string(),
        ));
      }
      return self.initialize_dynamic_array_fill(
        allocation,
        element,
        count_expr,
        value_expr,
        outer,
        stack_payload,
      );
    }
    // A rank-N uniform fill (`of 3 by 4 elements filled with v`) states its extents
    // in `fill_dims`; the value is replicated row-major over the whole block.
    if arr_lit.fill.is_some() && !arr_lit.fill_dims.is_empty() {
      return self.initialize_dynamic_array_fill_rank_n(
        allocation,
        element,
        rank,
        arr_lit,
        outer,
        stack_payload,
      );
    }
    // The literal's shape gives the per-dimension extents and the flat,
    // row-major element list. A rectangular type promises one compact block,
    // so ragged rows are a compile error here even if a produce site other
    // than a `var` declaration reached code generation.
    let (extents, elements) = Self::rectangular_literal_shape(rank, arr_lit)?;
    let count = if extents.contains(&0) {
      0
    } else {
      extents
        .iter()
        .try_fold(1u64, |acc, extent| acc.checked_mul(*extent))
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic array payload of {extents:?} elements overflows u64"
          ))
        })?
    };

    // The descriptor layout is shared with the ABI, so offsets come from the one
    // canonical field table rather than being spelled here.
    let fields = crate::ir::dynamic_array_descriptor_fields(rank).ok_or_else(|| {
      CompileError::Generic(format!(
        "no dynamic-array descriptor layout for rank {rank}"
      ))
    })?;
    let field_offset = |name: &str| -> CompileResult<u64> {
      fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.offset)
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic-array descriptor for rank {rank} has no '{name}' field"
          ))
        })
    };

    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot store elements of type '{element}' in a dynamic array: the element size is not positive"
      )));
    }
    let element_size = element_size as u64;

    let payload_is_stack = stack_payload.is_some();
    let payload = if count == 0 {
      // Zero-product shape: a null `ptr` and no payload allocation (§4.2.4).
      self.builder.const_null()
    } else if let Some(slot) = stack_payload {
      // Count-never-changes stack lowering (LDP-0003 §6.1.3): the frame slot is
      // the payload; no heap allocation is made.
      slot
    } else {
      if !self.builder.module().has_extern_func("__lale_malloc_u64") {
        return Err(CompileError::Generic(
          "`__lale_malloc_u64` is not declared in this module, so a dynamic array payload \
           cannot be allocated"
            .to_string(),
        ));
      }
      let bytes = count.checked_mul(element_size).ok_or_else(|| {
        CompileError::Generic(format!(
          "dynamic array payload of {count} elements × {element_size} bytes overflows u64"
        ))
      })?;
      let size = self.builder.const_uint(IrType::U64, bytes);
      self.emit_checked_alloc_at(
        size,
        "building an array literal",
        Some(arr_lit.location.source_file.clone()),
        arr_lit.location.line as i64,
        arr_lit.location.col as i64,
        outer,
      )?
    };

    if count != 0 {
      for (index, elem_expr) in elements.iter().enumerate() {
        let offset = self
          .builder
          .const_int(IrType::I64, (index as i64) * element_size as i64);
        let elem_ptr = self.builder.add(payload, offset, IrType::raw_ptr());
        // Elements are stored in order, so a failure while building element `k`
        // has to release the `k` already stored and this payload
        // (LDP-0003 Z3.17).
        let mut frames = outer.to_vec();
        let stored = self.builder.const_int(IrType::I64, index as i64);
        frames.push(CopyCleanup::Elements {
          payload,
          count: stored,
          element: (*element).clone(),
          payload_is_stack,
        });
        let saved_copy_frames = std::mem::replace(&mut self.copy_frames, frames.clone());
        let elem_result = self.generate_dynamic_array_element_value(elem_expr, element, &frames);
        self.copy_frames = saved_copy_frames;
        let elem_val = elem_result?;
        let value_type = self.get_value_type(elem_val);
        if value_type != *element {
          return Err(CompileError::Generic(format!(
            "dynamic array literal element {} has type '{value_type}', but the array's element type is '{element}' — use an explicit `as` conversion",
            index + 1
          )));
        }
        // A literal element is an rvalue this frame owns, so it is moved into
        // the new buffer. When it reads stored storage instead (a variable, a
        // field, or an array element), the owner keeps its buffers, so the new
        // buffer gets its own copy (LDP-0003 §3.1.1, LDP-0005 §2.1).
        let stored_read = self.expr_reads_stored_owning_value(elem_expr);
        let elem_val = if self.type_owns_heap_data(element) && stored_read {
          self.emit_owned_value_copy_guarded(elem_val, element, &frames)
        } else {
          elem_val
        };
        if !stored_read {
          // The new buffer owns the element now (LDP-0003 §3.1.1).
          self.take_statement_temp(elem_val);
        }
        self.builder.store(elem_val, elem_ptr);
      }
    }

    self.builder.store(payload, allocation);
    let rank_word = self.builder.const_uint(IrType::U64, rank);
    let rank_addr = self.add_descriptor_offset(allocation, field_offset("rank")?);
    self.builder.store(rank_word, rank_addr);
    for (dimension, extent) in extents.iter().enumerate() {
      let field_name = if rank == 1 {
        "count".to_string()
      } else {
        format!("count_{}", dimension + 1)
      };
      let count_word = self.builder.const_uint(IrType::U64, *extent);
      let count_addr = self.add_descriptor_offset(allocation, field_offset(&field_name)?);
      self.builder.store(count_word, count_addr);
    }
    // A rank-1 descriptor carries `capacity`; a rectangular descriptor has no
    // capacity word (a compact array's capacity is its count).
    if fields.iter().any(|field| field.name == "capacity") {
      let capacity_word = self.builder.const_uint(IrType::U64, count);
      let capacity_addr = self.add_descriptor_offset(allocation, field_offset("capacity")?);
      self.builder.store(capacity_word, capacity_addr);
    }
    Ok(())
  }

  /// Build one element value of a dynamic-array literal.
  ///
  /// A nested array literal (the jagged form, `[[1, 2], [3]]`) is constructed
  /// into a scratch descriptor slot and returned as a descriptor value; storing
  /// it into the outer payload transfers ownership of its own buffer and inner
  /// elements to the outer array (LDP-0003 §2.1.7). Every other element is
  /// generated with the declared element type as its context.
  fn generate_dynamic_array_element_value(
    &mut self,
    expr: &Expr,
    element: &IrType,
    outer: &[CopyCleanup],
  ) -> CompileResult<ValueId> {
    let inner_literal = match expr {
      Expr::ArrayLiteral(literal) => Some(literal),
      Expr::Grouped(grouped) => match grouped.as_ref() {
        Expr::ArrayLiteral(literal) => Some(literal),
        _ => None,
      },
      _ => None,
    };
    if let (
      IrType::DynamicArray {
        element: inner,
        rank,
      },
      Some(literal),
    ) = (element, inner_literal)
    {
      let slot = self.builder.alloca(element.clone());
      self.initialize_dynamic_array_from_literal(slot, inner, *rank, literal, outer, None)?;
      return Ok(self.builder.load(slot, element.clone()));
    }
    self.try_generate_expr_with_resolved_type(expr, Some(element))
  }

  /// Initialise a rank-1 dynamic array from the new `[fill N elements with v]`
  /// form. The count is a runtime value; the element expression is evaluated
  /// once and stored at every index. A zero count stores a null payload and does
  /// not evaluate the element expression (§2.1.2).
  /// Coerce a fill clause's value to the array's element type.
  ///
  /// A fill value must have the element type (§2.1.2). One case looks like a
  /// mismatch but is not: a variant constructor returns “a value of the enum
  /// type” (`lale.md` § Variant Constructors), while its IR value keeps the
  /// variant struct type until it is converted. A declaration already performs
  /// that conversion (`var x as Thing = Nothing`), so the fill performs it too —
  /// no `as` is needed for a value that already has the element type.
  fn coerce_fill_value(&mut self, value: ValueId, element: &IrType) -> CompileResult<ValueId> {
    let value_type = self.get_value_type(value);
    if value_type == *element {
      return Ok(value);
    }
    if let IrType::Struct { name: element_name } = element
      && let IrType::Struct { name: value_name } = &value_type
      && self.is_enum_variant_type(value_name, element_name)
    {
      return Ok(self.generate_type_conversion(value, value_type, element.clone()));
    }
    Err(CompileError::Generic(format!(
      "dynamic array fill value has type '{value_type}', but the array's element type is '{element}' — use an explicit `as` conversion"
    )))
  }

  /// Generate a single value for a uniform fill (rank-1 and rectangular forms).
  fn initialize_dynamic_array_fill(
    &mut self,
    allocation: ValueId,
    element: &IrType,
    count_expr: &Expr,
    value_expr: &Expr,
    outer: &[CopyCleanup],
    stack_payload: Option<ValueId>,
  ) -> CompileResult<()> {
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot store elements of type '{element}' in a dynamic array: the element size is not positive"
      )));
    }
    let fields = crate::ir::dynamic_array_descriptor_fields(1).ok_or_else(|| {
      CompileError::Generic("no dynamic-array descriptor layout for rank 1".to_string())
    })?;
    let field_offset = |name: &str| -> CompileResult<u64> {
      fields
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.offset)
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic-array descriptor for rank 1 has no '{name}' field"
          ))
        })
    };

    let count = self.generate_expr_with_resolved_type(count_expr, Some(&IrType::U64));
    let count_ty = self.get_value_type(count);
    let count = if count_ty == IrType::U64 {
      count
    } else {
      self.generate_type_conversion(count, count_ty, IrType::U64)
    };

    // rank, count, and capacity are the same in both branches; only the `ptr`
    // word differs (null for a zero count, the payload address otherwise).
    let rank_off = field_offset("rank")?;
    let count_off = field_offset("count")?;
    let capacity_off = field_offset("capacity")?;
    let rank_word = self.builder.const_uint(IrType::U64, 1);
    let rank_addr = self.add_descriptor_offset(allocation, rank_off);
    self.builder.store(rank_word, rank_addr);
    let count_addr = self.add_descriptor_offset(allocation, count_off);
    self.builder.store(count, count_addr);
    let capacity_addr = self.add_descriptor_offset(allocation, capacity_off);
    self.builder.store(count, capacity_addr);

    let zero = self.builder.const_uint(IrType::U64, 0);
    let is_zero = self.builder.eq(count, zero);
    let zero_block = self.builder.create_block("fill.zero");
    let nonzero = self.builder.create_block("fill.nonzero");
    let done = self.builder.create_block("fill.done");
    self.builder.cond_br(is_zero, zero_block, nonzero);

    self.builder.position_at(zero_block);
    let null_ptr = self.builder.const_null();
    self.builder.store(null_ptr, allocation);
    self.builder.br(done);

    self.builder.position_at(nonzero);
    let saved_copy_frames = std::mem::replace(&mut self.copy_frames, outer.to_vec());
    let value_result = self.generate_dynamic_array_element_value(value_expr, element, outer);
    self.copy_frames = saved_copy_frames;
    let value = value_result?;
    let value = self.coerce_fill_value(value, element)?;
    // A seed read from stored storage is borrowed: the per-slot copies and the
    // release below must not touch the origin, so the fill takes its own value
    // (LDP-0003 §3.1.1).
    let value =
      if self.type_owns_heap_data(element) && self.expr_reads_stored_owning_value(value_expr) {
        self.emit_owned_value_copy(value, element)
      } else {
        value
      };
    // Materialise an owning seed once before the copy loop: a literal `text`
    // seed carries its bytes inline, and extracting the data pointer per
    // iteration would allocate a fresh temporary string on every copy.
    let value = if self.type_owns_heap_data(element) {
      let seed_slot = self.builder.alloca(element.clone());
      self.builder.store(value, seed_slot);
      self.builder.load(seed_slot, element.clone())
    } else {
      value
    };
    let elem_size = self.builder.const_uint(IrType::U64, element_size as u64);
    let payload_is_stack = stack_payload.is_some();
    let payload = if let Some(slot) = stack_payload {
      // Count-never-changes stack lowering (LDP-0003 §6.1.3): the frame slot is
      // the payload; no heap allocation is made.
      slot
    } else {
      if !self.builder.module().has_extern_func("__lale_malloc_u64") {
        return Err(CompileError::Generic(
          "`__lale_malloc_u64` is not declared in this module, so a dynamic array payload \
           cannot be allocated"
            .to_string(),
        ));
      }
      let bytes = self
        .builder
        .checked_mul(count, elem_size, IrType::U64, String::new(), 0, 0);
      self.emit_checked_alloc_at(bytes, "building a filled array", None, 0, 0, outer)?
    };

    // Loop: for i in 0..count, store the value at payload + i * element_size.
    let counter = self.builder.alloca(IrType::U64);
    self.builder.store(zero, counter);
    let header = self.builder.create_block("fill.loop");
    let body = self.builder.create_block("fill.body");
    let exit = self.builder.create_block("fill.exit");
    self.builder.br(header);

    self.builder.position_at(header);
    let i = self.builder.load(counter, IrType::U64);
    let less = self.builder.lt(i, count);
    self.builder.cond_br(less, body, exit);

    self.builder.position_at(body);
    let i_val = self.builder.load(counter, IrType::U64);
    let offset = self.builder.mul(i_val, elem_size, IrType::U64);
    let elem_ptr = self.builder.add(payload, offset, IrType::raw_ptr());
    // Every slot must own an independent payload when the element type owns
    // heap data: storing the shared seed in N slots would alias N values onto
    // one buffer, which the per-element destructor would then free N times. The
    // seed itself is only read here — it belongs to the expression that
    // produced it (LDP-0003 §3.1.1). A failing copy releases the slots already
    // filled and the payload (Annex B).
    let mut frames = outer.to_vec();
    frames.push(CopyCleanup::Elements {
      payload,
      count: i_val,
      element: element.clone(),
      payload_is_stack,
    });
    let slot_value = if self.type_owns_heap_data(element) {
      self.emit_owned_value_copy_guarded(value, element, &frames)
    } else {
      value
    };
    self.builder.store(slot_value, elem_ptr);
    let one = self.builder.const_uint(IrType::U64, 1);
    let next = self.builder.add(i_val, one, IrType::U64);
    self.builder.store(next, counter);
    self.builder.br(header);

    self.builder.position_at(exit);
    self.builder.store(payload, allocation);
    // The seed owns its own buffer. Every slot received an independent deep
    // copy, so the seed's buffer is no longer needed — release it here, on the
    // non-zero path only (a zero count never evaluates the seed, and a
    // statement-end release cannot name a value a skipped branch never defined).
    // A descriptor *value* must be materialised in a slot first, because the
    // destructor takes an address (`Destroy` rejects a descriptor value).
    if self.type_owns_heap_data(element) {
      self.release_owned_temp(value, element.clone());
    }
    self.builder.br(done);

    self.builder.position_at(done);
    Ok(())
  }

  /// `of d1 by … by dN elements filled with v` — one compact row-major block,
  /// with a deep copy of the value per element (LDP-0003 §2.1.2, §2.1.7).
  fn initialize_dynamic_array_fill_rank_n(
    &mut self,
    allocation: ValueId,
    element: &IrType,
    rank: u64,
    arr_lit: &ArrayLiteral,
    outer: &[CopyCleanup],
    stack_payload: Option<ValueId>,
  ) -> CompileResult<()> {
    let Some(value_expr) = arr_lit.fill.as_deref() else {
      return Err(CompileError::Generic(
        "a rank-N fill clause has no fill value".to_string(),
      ));
    };
    let dim_exprs = &arr_lit.fill_dims;
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot store elements of type '{element}' in a dynamic array: the element size is not positive"
      )));
    }
    let fields = crate::ir::dynamic_array_descriptor_fields(rank).ok_or_else(|| {
      CompileError::Generic(format!(
        "no dynamic-array descriptor layout for rank {rank}"
      ))
    })?;
    let field_offset = |name: &str| -> CompileResult<u64> {
      fields
        .iter()
        .find(|f| f.name == name)
        .map(|f| f.offset)
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic-array descriptor for rank {rank} has no '{name}' field"
          ))
        })
    };

    let rank_off = field_offset("rank")?;
    let rank_word = self.builder.const_uint(IrType::U64, rank);
    let rank_addr = self.add_descriptor_offset(allocation, rank_off);
    self.builder.store(rank_word, rank_addr);

    // Each extent is stored in its own descriptor word. The zero check comes
    // **before** the product, so a huge extent next to a zero one cannot trap
    // (LDP-0003 §2.1.7): the product is only formed when every extent is nonzero.
    let zero = self.builder.const_uint(IrType::U64, 0);
    let mut counts: Vec<ValueId> = Vec::with_capacity(dim_exprs.len());
    let mut any_zero = self.builder.const_bool(false);
    for (index, dim_expr) in dim_exprs.iter().enumerate() {
      let count = self.generate_expr_with_resolved_type(dim_expr, Some(&IrType::U64));
      let count_ty = self.get_value_type(count);
      let count = if count_ty == IrType::U64 {
        count
      } else {
        self.generate_type_conversion(count, count_ty, IrType::U64)
      };
      let name = format!("count_{}", index + 1);
      let off = field_offset(&name)?;
      let addr = self.add_descriptor_offset(allocation, off);
      self.builder.store(count, addr);
      let is_zero = self.builder.eq(count, zero);
      any_zero = self.builder.or(any_zero, is_zero);
      counts.push(count);
    }

    let zero_block = self.builder.create_block("fill.zero");
    let nonzero = self.builder.create_block("fill.nonzero");
    let done = self.builder.create_block("fill.done");
    self.builder.cond_br(any_zero, zero_block, nonzero);

    self.builder.position_at(zero_block);
    let null_ptr = self.builder.const_null();
    self.builder.store(null_ptr, allocation);
    self.builder.br(done);

    self.builder.position_at(nonzero);
    // Every extent is nonzero here, so the product cannot be zero; a product that
    // overflows u64 is a clean failure before any allocation.
    let mut product = self.builder.const_uint(IrType::U64, 1);
    for count in &counts {
      product = self
        .builder
        .checked_mul(product, *count, IrType::U64, String::new(), 0, 0);
    }
    let saved_copy_frames = std::mem::replace(&mut self.copy_frames, outer.to_vec());
    let value_result = self.generate_dynamic_array_element_value(value_expr, element, outer);
    self.copy_frames = saved_copy_frames;
    let value = value_result?;
    let value = self.coerce_fill_value(value, element)?;
    // A seed read from stored storage is borrowed: the per-slot copies and the
    // release below must not touch the origin, so the fill takes its own value
    // (LDP-0003 §3.1.1).
    let value =
      if self.type_owns_heap_data(element) && self.expr_reads_stored_owning_value(value_expr) {
        self.emit_owned_value_copy(value, element)
      } else {
        value
      };
    // Materialise an owning seed once before the copy loop: a literal `text`
    // seed carries its bytes inline, and extracting the data pointer per
    // iteration would allocate a fresh temporary string on every copy.
    let value = if self.type_owns_heap_data(element) {
      let seed_slot = self.builder.alloca(element.clone());
      self.builder.store(value, seed_slot);
      self.builder.load(seed_slot, element.clone())
    } else {
      value
    };
    if !self.builder.module().has_extern_func("__lale_malloc_u64") && stack_payload.is_none() {
      return Err(CompileError::Generic(
        "`__lale_malloc_u64` is not declared in this module, so a dynamic array payload \
         cannot be allocated"
          .to_string(),
      ));
    }
    let elem_size = self.builder.const_uint(IrType::U64, element_size as u64);
    let payload_is_stack = stack_payload.is_some();
    let payload = if let Some(slot) = stack_payload {
      // Count-never-changes stack lowering (LDP-0003 §6.1.3): the frame slot is
      // the payload; no heap allocation is made.
      slot
    } else {
      let bytes = self
        .builder
        .checked_mul(product, elem_size, IrType::U64, String::new(), 0, 0);
      self.emit_checked_alloc_at(bytes, "building a filled array", None, 0, 0, outer)?
    };

    let counter = self.builder.alloca(IrType::U64);
    self.builder.store(zero, counter);
    let header = self.builder.create_block("fill.loop");
    let body = self.builder.create_block("fill.body");
    let exit = self.builder.create_block("fill.exit");
    self.builder.br(header);

    self.builder.position_at(header);
    let i = self.builder.load(counter, IrType::U64);
    let less = self.builder.lt(i, product);
    self.builder.cond_br(less, body, exit);

    self.builder.position_at(body);
    let i_val = self.builder.load(counter, IrType::U64);
    let offset = self.builder.mul(i_val, elem_size, IrType::U64);
    let elem_ptr = self.builder.add(payload, offset, IrType::raw_ptr());
    let slot_value = if self.type_owns_heap_data(element) {
      let mut frames = outer.to_vec();
      frames.push(CopyCleanup::Elements {
        payload,
        count: i_val,
        element: element.clone(),
        payload_is_stack,
      });
      self.emit_owned_value_copy_guarded(value, element, &frames)
    } else {
      value
    };
    self.builder.store(slot_value, elem_ptr);
    let one = self.builder.const_uint(IrType::U64, 1);
    let next = self.builder.add(i_val, one, IrType::U64);
    self.builder.store(next, counter);
    self.builder.br(header);

    self.builder.position_at(exit);
    self.builder.store(payload, allocation);
    if self.type_owns_heap_data(element) {
      self.release_owned_temp(value, element.clone());
    }
    self.builder.br(done);

    self.builder.position_at(done);
    Ok(())
  }

  /// Derive a rectangular literal's per-dimension extents and its flat,
  /// row-major element list.
  ///
  /// Every level below the innermost must be an array literal, and siblings at
  /// the same depth must have equal length — the invariants that let the
  /// payload be one compact row-major block. Semantic analysis reports ragged
  /// rows for a declared rectangular type; the same shape is verified again so
  /// a literal reaching code generation from another position (a return, say)
  /// fails with a compile error instead of being truncated.
  fn rectangular_literal_shape<'e>(
    rank: u64,
    arr_lit: &'e ArrayLiteral,
  ) -> CompileResult<(Vec<u64>, Vec<&'e Expr>)> {
    let mut extents = vec![arr_lit.elements.len() as u64];
    let mut level: Vec<&'e Expr> = arr_lit.elements.iter().collect();
    for depth in 1..rank {
      let mut extent = 0u64;
      let mut have_extent = false;
      let mut next: Vec<&'e Expr> = Vec::new();
      for expr in &level {
        let Expr::ArrayLiteral(inner) = expr else {
          return Err(CompileError::Generic(format!(
            "a {rank}D dynamic array initialiser must nest array literals {rank} levels deep; \
             an element at depth {depth} is not an array literal"
          )));
        };
        let length = inner.elements.len() as u64;
        if !have_extent {
          extent = length;
          have_extent = true;
        } else if extent != length {
          return Err(CompileError::Generic(
            "rectangular array initialiser has rows of differing lengths; \
             a rectangular type requires equal extents in every dimension"
              .to_string(),
          ));
        }
        next.extend(inner.elements.iter());
      }
      // A dimension with no rows has extent zero: the product is then zero and
      // the descriptor takes the zero-product shape.
      extents.push(extent);
      level = next;
    }
    Ok((extents, level))
  }

  /// The compile-time constant of a dynamic-array initialiser, for a global's
  /// static initialiser (LDP-0003 §2.1.6).
  ///
  /// The constant keeps the literal's nesting (`[[1, 2], [3, 4]]` for rank 2), so
  /// the printed IR renders a folded global exactly like the source literal that
  /// produced it. `None` means some part is not a compile-time constant — a
  /// runtime element, a runtime fill count, or an element type with no constant
  /// spelling — and module load keeps the runtime construction path.
  ///
  /// There is no size cap: §2.1.6 requires every constant global to be static,
  /// so a large literal is folded like any other (the compiler's memory cost is
  /// the program author's choice).
  fn dynamic_array_constant(
    &self,
    element: &IrType,
    rank: u64,
    arr_lit: &ArrayLiteral,
  ) -> Option<Constant> {
    let _phase = crate::compiler_oom::PhaseGuard::enter("folding a module-level initialiser");
    // `[fill N elements with v]` is rank-1 and needs a constant count and value.
    if let (Some(count_expr), Some(value_expr)) = (&arr_lit.fill_count, &arr_lit.fill) {
      if rank != 1 {
        return None;
      }
      let count = match self.eval_const_typed(count_expr, Some(&IrType::U64)) {
        EvalResult::Value(ConstValue::Uint(count)) => count,
        EvalResult::Value(ConstValue::Int(count)) if count >= 0 => count as u64,
        _ => return None,
      };
      // A zero-count fill does not evaluate its element expression, so it folds
      // without needing that expression to be constant.
      if count == 0 {
        return Some(Constant::Array(Vec::new()));
      }
      let value = self.element_constant(value_expr, element)?;
      return Some(Constant::Array(vec![value; count as usize]));
    }
    if arr_lit.fill.is_some() {
      return None;
    }
    // The declared shape gives the extents. A ragged or mis-nested literal is
    // already a compile error, so a malformed shape stays on the runtime path
    // here rather than folding something the type does not describe.
    let (extents, flat) = match Self::rectangular_literal_shape(rank, arr_lit) {
      Ok(shape) => shape,
      Err(_) => return None,
    };
    let count = if extents.contains(&0) {
      0
    } else {
      extents
        .iter()
        .try_fold(1u64, |product, extent| product.checked_mul(*extent))?
    };
    if flat.len() as u64 != count {
      return None;
    }
    self.nested_literal_constant(element, rank, arr_lit)
  }

  /// The constant for one level of a rectangular initialiser.
  fn nested_literal_constant(
    &self,
    element: &IrType,
    rank: u64,
    arr_lit: &ArrayLiteral,
  ) -> Option<Constant> {
    if rank > 1 {
      let mut rows = Vec::with_capacity(arr_lit.elements.len());
      for row in &arr_lit.elements {
        let inner = match row {
          Expr::ArrayLiteral(inner) => inner,
          Expr::Grouped(grouped) => match grouped.as_ref() {
            Expr::ArrayLiteral(inner) => inner,
            _ => return None,
          },
          _ => return None,
        };
        rows.push(self.nested_literal_constant(element, rank - 1, inner)?);
      }
      return Some(Constant::Array(rows));
    }
    let mut values = Vec::with_capacity(arr_lit.elements.len());
    for value in &arr_lit.elements {
      values.push(self.element_constant(value, element)?);
    }
    Some(Constant::Array(values))
  }

  /// The constant for one element expression of the declared element type.
  ///
  /// A `text` element is its bytes (materialised in static storage), a struct
  /// element is its constructor call folded field by field, and a read out of a
  /// folded aggregate already has that element's constant spelling — so an
  /// owning element type folds as completely as a scalar one (LDP-0003 §2.1.6).
  fn element_constant(&self, expr: &Expr, ty: &IrType) -> Option<Constant> {
    let expr = match expr {
      Expr::Grouped(inner) => inner.as_ref(),
      other => other,
    };
    // A read out of a constant aggregate: `m[2]` is a row, `pts[2]` is a struct
    // value. The constant already has the element's shape; only an aggregate
    // declared type can take it (a scalar read folds through `eval_const`).
    if matches!(expr, Expr::ArrayIndex(_) | Expr::MemberAccess(_))
      && let Some(constant) = self.constant_aggregate(expr)
    {
      // A constant whose element shape matches an aggregate declared type.
      let fits = matches!(
        (&constant, ty),
        (Constant::Array(_), IrType::DynamicArray { .. })
          | (
            Constant::Struct(_) | Constant::Variant { .. },
            IrType::Struct { .. }
          )
      );
      if fits {
        return Some(constant);
      }
    }
    // `value of o` over a folded optional aggregate yields that payload. An
    // absent optional would abort at runtime, so it has no constant.
    if let Expr::Unary(un) = expr
      && matches!(un.operator, UnaryOp::ValueOf)
      && let Some(Constant::Optional(Some(payload))) = self.constant_aggregate(&un.operand)
    {
      let fits = matches!(
        (payload.as_ref(), ty),
        (Constant::Array(_), IrType::DynamicArray { .. })
          | (
            Constant::Struct(_) | Constant::Variant { .. },
            IrType::Struct { .. }
          )
      );
      if fits {
        return Some(*payload);
      }
    }
    match ty {
      IrType::Struct { name } if name == "text" => {
        let Expr::StringLiteral(literal) = expr else {
          return None;
        };
        let mut text = String::new();
        for part in &literal.parts {
          match part {
            StringPart::Text(chunk) => text.push_str(&chunk.node),
            // An embedded value would need the runtime's number formatting.
            StringPart::EmbeddedValue(_) => return None,
          }
        }
        Some(Constant::String(text))
      }
      IrType::Struct { name } if name == "binary" => match expr {
        Expr::BinaryLiteral(literal) => Some(Constant::Binary(literal.bytes.clone())),
        _ => None,
      },
      // An enum value is written as a variant constructor under an explicit
      // `as Enum` conversion: `Nothing as Thing`, `Named("x") as Thing`.
      IrType::Struct { name } if self.enum_types.contains(name) => {
        self.enum_variant_constant(expr, name)
      }
      IrType::Struct { name } => {
        // A struct value is written as its constructor call: `Person("ann", 30)`.
        let Expr::FnCallExpr(call) = expr else {
          return None;
        };
        if call.target.node.len() != 1 || call.target.node[0] != *name {
          return None;
        }
        let fields = self.builder.module().struct_def(name)?.fields.clone();
        if fields.len() != call.arguments.len() {
          return None;
        }
        let mut values = Vec::with_capacity(fields.len());
        for ((field_name, field_ty), argument) in fields.iter().zip(&call.arguments) {
          values.push((
            field_name.clone(),
            self.element_constant(argument, field_ty)?,
          ));
        }
        Some(Constant::Struct(values))
      }
      // A nested dynamic array is the jagged form (LDP-0003); it folds through
      // the same literal path as a top-level array global. An identifier seeds
      // the value from another constant array global. An optional has no
      // constant spelling yet, and an inline fixed-array field has no
      // single-value representation to fold into.
      IrType::DynamicArray { element, rank } => match expr {
        Expr::ArrayLiteral(literal) => self.dynamic_array_constant(element, *rank, literal),
        Expr::Identifier(id) => self.array_global_constant(id.name(), ty),
        _ => None,
      },
      IrType::Optional(inner) => match expr {
        // `nothing` is the absent optional. Its payload is never read, so no
        // inner constant is needed (LDP-0003 §2.1.6).
        Expr::NothingExpr => Some(Constant::Optional(None)),
        other => self
          .element_constant(other, inner)
          .map(|value| Constant::Optional(Some(Box::new(value)))),
      },
      IrType::Array { .. } | IrType::Void => None,
      _ => {
        if let Expr::CharLiteral(literal) = expr {
          // A `char` is its code point in the IR (a `u32`), so a character
          // literal folds into any integer element type.
          return Self::scalar_constant(&ConstValue::Uint(literal.value as u64), ty);
        }
        match self.eval_const_typed(expr, Some(ty)) {
          EvalResult::Value(value) => Self::scalar_constant(&value, ty),
          EvalResult::Unknown | EvalResult::Trap => None,
        }
      }
    }
  }

  /// The static initialiser of another constant module-level array
  /// (`var copy as array of T = seed`).
  ///
  /// The analyzer admits this form only when `seed` is never reassigned or
  /// aliased anywhere in the program, so its declared initial value is its value
  /// at every use. The folder therefore copies that constant (LDP-0003 §2.1.6).
  fn array_global_constant(&self, name: &str, expected: &IrType) -> Option<Constant> {
    let info = self.lookup_var(name)?;
    let global = self.builder.module().global(info.global_id?)?;
    if &global.ty != expected || !matches!(global.ty, IrType::DynamicArray { .. }) {
      return None;
    }
    global.initializer.clone()
  }

  /// The constant for one enum value: a variant constructor under an explicit
  /// conversion to the enum type (LDP-0003 §2.1.6).
  ///
  /// The variant's IR type carries the discriminant at field 0 and the payload
  /// fields after it, so the constant names that type and copies the fields by
  /// name. Materialisation then lays it out with the variant's own offsets.
  fn enum_variant_constant(&self, expr: &Expr, enum_name: &str) -> Option<Constant> {
    let mut expr = expr;
    while let Expr::Grouped(inner) = expr {
      expr = inner;
    }
    // A typed element position supplies the enum type, so the explicit
    // `as Enum` conversion is optional here (an array literal still needs it,
    // because a literal has no element type of its own). When present, the
    // conversion must name this same enum.
    let operand = match expr {
      Expr::Conversion(conversion) => {
        if TypeInference::type_name_to_string(&conversion.target_type) != enum_name {
          return None;
        }
        let mut inner = &*conversion.operand;
        while let Expr::Grouped(grouped) = inner {
          inner = grouped;
        }
        inner
      }
      other => other,
    };
    let (variant_name, arguments): (&str, &[Expr]) = match operand {
      Expr::Identifier(id) => (id.name(), &[]),
      Expr::FnCallExpr(call) => {
        let name = call.target.node.last()?;
        (name.as_str(), call.arguments.as_slice())
      }
      _ => return None,
    };
    let discriminant = self
      .enum_variants
      .get(enum_name)?
      .iter()
      .find(|(name, _)| name == variant_name)?
      .1;
    let variant_type = format!("{enum_name}__{variant_name}");
    let fields = self
      .builder
      .module()
      .struct_def(&variant_type)?
      .fields
      .clone();
    // Field 0 is `__discriminant`; the rest are the payload, in declaration
    // order.
    let payload = fields.get(1..)?;
    if payload.len() != arguments.len() {
      return None;
    }
    let mut values = Vec::with_capacity(fields.len());
    values.push((
      "__discriminant".to_string(),
      Constant::Int(discriminant as i64),
    ));
    for ((field_name, field_ty), argument) in payload.iter().zip(arguments) {
      values.push((
        field_name.clone(),
        self.element_constant(argument, field_ty)?,
      ));
    }
    Some(Constant::Variant {
      variant_type,
      fields: values,
    })
  }

  /// Map a folded scalar onto the constant form its declared type stores.
  ///
  /// A numeric literal may reach an element of a different numeric type (Lale
  /// infers a literal's type from its context), so the conversion happens here
  /// rather than at materialisation time.
  fn scalar_constant(value: &ConstValue, ty: &IrType) -> Option<Constant> {
    let is_unsigned = matches!(ty, IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64);
    match (ty, value) {
      (IrType::Bool, ConstValue::Bool(value)) => Some(Constant::Bool(*value)),
      (IrType::F16 | IrType::F32 | IrType::F64, ConstValue::Float(bits)) => {
        Some(Constant::Float(f64::from_bits(*bits)))
      }
      (IrType::F16 | IrType::F32 | IrType::F64, ConstValue::Int(value)) => {
        Some(Constant::Float(*value as f64))
      }
      (IrType::F16 | IrType::F32 | IrType::F64, ConstValue::Uint(value)) => {
        Some(Constant::Float(*value as f64))
      }
      (_, ConstValue::Int(value)) => Some(if is_unsigned {
        Constant::Uint(*value as u64)
      } else {
        Constant::Int(*value)
      }),
      (_, ConstValue::Uint(value)) => Some(if is_unsigned {
        Constant::Uint(*value)
      } else {
        Constant::Int(*value as i64)
      }),
      (IrType::Byte, ConstValue::Binary(bytes)) if bytes.len() == 1 => {
        Some(Constant::Uint(bytes[0] as u64))
      }
      (IrType::Struct { name }, ConstValue::Binary(bytes)) if name == "binary" => {
        Some(Constant::Binary(bytes.clone()))
      }
      _ => None,
    }
  }

  /// Address of a descriptor field: `allocation + offset`.
  fn add_descriptor_offset(&mut self, allocation: ValueId, offset: u64) -> ValueId {
    let offset = self.builder.const_int(IrType::I64, offset as i64);
    self.builder.add(allocation, offset, IrType::raw_ptr())
  }

  /// Emit `Destroy` for a dynamic array, freeing owning elements first.
  ///
  /// The descriptor's own `Destroy` releases the element buffer. When the
  /// element type owns heap data (`text`, a struct/optional/vector with an
  /// owning component), every element is recursively destroyed first through
  /// `Instruction::Destroy { value, ty }` (the interpreter's per-value
  /// destructor), then the buffer is released as before. `value` is the
  /// descriptor's address at every call site (a variable slot, a global, or a
  /// materialised temporary).
  fn emit_dynamic_array_destroy(&mut self, value: ValueId, ty: IrType) {
    if let IrType::DynamicArray { element, rank } = &ty
      && self.type_owns_heap_data(element)
    {
      let element = (**element).clone();
      let rank = *rank;
      self.emit_dynamic_array_element_destroy_loop(value, &element, rank);
    }
    self.builder.destroy(value, ty);
  }

  /// Destroy every element of the array whose descriptor lives at `descriptor`.
  fn emit_dynamic_array_element_destroy_loop(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    rank: u64,
  ) {
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot destroy elements of '{element}': element size {element_size} is not positive");
    }
    let fields = match crate::ir::dynamic_array_descriptor_fields(rank) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank {rank}"),
    };
    let ptr_offset = match fields.iter().find(|field| field.name == "ptr") {
      Some(field) => field.offset,
      None => ice!("dynamic-array descriptor for rank {rank} has no 'ptr' field"),
    };
    let payload_address = self.add_descriptor_offset(descriptor, ptr_offset);
    let payload = self.builder.load(payload_address, IrType::raw_ptr());
    let count = self.load_dynamic_array_count_i64(descriptor, rank);

    let counter = self.builder.alloca(IrType::I64);
    let zero = self.builder.const_int(IrType::I64, 0);
    self.builder.store(zero, counter);
    let one = self.builder.const_int(IrType::I64, 1);
    let stride = self.builder.const_int(IrType::I64, element_size);

    let condition = self.builder.create_block("destroy.elements.cond");
    let body = self.builder.create_block("destroy.elements.body");
    let exit = self.builder.create_block("destroy.elements.exit");
    self.builder.br(condition);

    self.builder.position_at(condition);
    let index = self.builder.load(counter, IrType::I64);
    let more = self.builder.lt(index, count);
    self.builder.cond_br(more, body, exit);

    self.builder.position_at(body);
    let index = self.builder.load(counter, IrType::I64);
    let offset = self.builder.mul(index, stride, IrType::I64);
    let address = self.builder.add(payload, offset, IrType::raw_ptr());
    if matches!(element, IrType::DynamicArray { .. }) {
      // A nested array is a descriptor stored inline in the payload. Destroy it
      // through its address so the recursion reaches its own elements and
      // buffer; a loaded descriptor value owns no addressable payload.
      self.emit_dynamic_array_destroy(address, element.clone());
    } else if matches!(element, IrType::Lexicon { .. }) {
      // A lexicon element is a descriptor stored inline in the payload; its
      // destructor takes the slot address (LDP-0005 §3.7.3).
      self.builder.destroy(address, element.clone());
    } else {
      let value = self.builder.load(address, element.clone());
      self.builder.destroy(value, element.clone());
    }
    let index = self.builder.load(counter, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, counter);
    self.builder.br(condition);

    self.builder.position_at(exit);
  }

  /// Deep-copy a dynamic array value, copying owning elements one at a time.
  ///
  /// `source` is a descriptor value (a by-value parameter, a loaded variable, or
  /// a returned global) or a descriptor address (a nested element of a jagged
  /// array); a pointer is loaded first. Non-owning element types keep the
  /// word-level `DeepCopy` path. An owning element type gets a fresh buffer whose
  /// elements are each copied in turn, recursing through a nested array element
  /// so a jagged copy never aliases an inner row. The zero-product shape stays a
  /// null `ptr` with no allocation.
  fn emit_dynamic_array_deep_copy(&mut self, source: ValueId, array_type: &IrType) -> ValueId {
    self.emit_dynamic_array_deep_copy_guarded(source, array_type, &[])
  }

  /// [`Self::emit_dynamic_array_deep_copy`] carrying the enclosing partial
  /// copies, so a failed allocation anywhere in the recursion releases them
  /// before the abort (LDP-0003 Z3.17).
  fn emit_dynamic_array_deep_copy_guarded(
    &mut self,
    source: ValueId,
    array_type: &IrType,
    outer: &[CopyCleanup],
  ) -> ValueId {
    let IrType::DynamicArray { element, rank } = array_type else {
      ice!("emit_dynamic_array_deep_copy called with non-array type '{array_type}'");
    };
    // A pointer source is a descriptor address; a reference source is a pointer
    // too (the reference value). Load the descriptor value so both the
    // word-level copy and the per-element loop see the same shape.
    let source = match self.get_value_type(source) {
      IrType::Ptr(_) | IrType::Reference { .. } => self.builder.load(source, array_type.clone()),
      _ => source,
    };
    // A non-owning element type needs no per-element copy, so the word-level
    // `DeepCopy` is enough — but only when this copy stands alone. Inside an
    // enclosing copy it must still be built element by element: the enclosing
    // partial payload has to be releasable if one of these allocations fails
    // (LDP-0003 Annex B, Z3.17).
    if !self.type_owns_heap_data(element) && outer.is_empty() {
      return self.builder.deep_copy(source, array_type.clone());
    }
    let element = (**element).clone();
    let rank = *rank;

    let fields = match crate::ir::dynamic_array_descriptor_fields(rank) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank {rank}"),
    };
    let descriptor_name = array_type.to_string();
    let mut words = Vec::with_capacity(fields.len());
    for (index, _field) in fields.iter().enumerate() {
      let word_type = if index == 0 {
        IrType::raw_ptr()
      } else {
        IrType::U64
      };
      words.push(
        self
          .builder
          .extract_field(source, &descriptor_name, index as u32, word_type),
      );
    }
    let source_payload = words[0];

    let mut count: Option<ValueId> = None;
    for (index, field) in fields.iter().enumerate() {
      if field.name == "count" || field.name.starts_with("count_") {
        count = Some(match count {
          None => words[index],
          Some(product) => {
            self
              .builder
              .checked_mul(product, words[index], IrType::U64, String::new(), 0, 0)
          }
        });
      }
    }
    let count = match count {
      Some(count) => count,
      None => ice!("dynamic-array descriptor for rank {rank} has no count field"),
    };

    let element_size = self.ir_type_size(&element);
    if element_size <= 0 {
      ice!("cannot deep-copy elements of '{element}': element size {element_size} is not positive");
    }

    // Allocate the destination payload, preserving the zero-product shape: a
    // zero count keeps a null pointer and allocates nothing.
    let payload_slot = self.builder.alloca(IrType::raw_ptr());
    let zero_count = self.builder.const_uint(IrType::U64, 0);
    let is_empty = self.builder.eq(count, zero_count);
    let empty_block = self.builder.create_block("dyncopy.empty");
    let alloc_block = self.builder.create_block("dyncopy.alloc");
    let merge_block = self.builder.create_block("dyncopy.merge");
    self.builder.cond_br(is_empty, empty_block, alloc_block);

    self.builder.position_at(empty_block);
    let null = self.builder.const_null();
    self.builder.store(null, payload_slot);
    self.builder.br(merge_block);

    self.builder.position_at(alloc_block);
    if !self.builder.module().has_extern_func("__lale_malloc_u64") {
      ice!(
        "`__lale_malloc_u64` is not declared in this module, so a dynamic array copy \
         cannot allocate its payload"
      );
    }
    let element_size_u64 = self.builder.const_uint(IrType::U64, element_size as u64);
    let bytes = self
      .builder
      .checked_mul(count, element_size_u64, IrType::U64, String::new(), 0, 0);
    let allocation = match self.emit_checked_alloc_at(bytes, "copying an array", None, 0, 0, outer)
    {
      Ok(allocation) => allocation,
      // The only failure is a module without `__lale_malloc_u64`, which the check
      // above already rejects, so reaching this is a compiler bug.
      Err(error) => ice!("cannot allocate a dynamic-array copy: {error}"),
    };
    self.builder.store(allocation, payload_slot);
    self.builder.br(merge_block);

    self.builder.position_at(merge_block);
    let destination_payload = self.builder.load(payload_slot, IrType::raw_ptr());

    let counter = self.builder.alloca(IrType::I64);
    let zero = self.builder.const_int(IrType::I64, 0);
    let one = self.builder.const_int(IrType::I64, 1);
    let stride = self.builder.const_int(IrType::I64, element_size);
    let count = self.builder.bitcast(count, IrType::I64);
    self.builder.store(zero, counter);

    let condition = self.builder.create_block("dyncopy.cond");
    let body = self.builder.create_block("dyncopy.body");
    let exit = self.builder.create_block("dyncopy.exit");
    self.builder.br(condition);

    self.builder.position_at(condition);
    let index = self.builder.load(counter, IrType::I64);
    let more = self.builder.lt(index, count);
    self.builder.cond_br(more, body, exit);

    self.builder.position_at(body);
    let index = self.builder.load(counter, IrType::I64);
    let offset = self.builder.mul(index, stride, IrType::I64);
    let source_address = self.builder.add(source_payload, offset, IrType::raw_ptr());
    // This frame's own partial copy, plus the enclosing ones, is what an
    // element's allocation failure has to release: `index` elements are already
    // stored, and the element being copied now is not.
    let mut frames = outer.to_vec();
    frames.push(CopyCleanup::Elements {
      payload: destination_payload,
      count: index,
      element: element.clone(),
      payload_is_stack: false,
    });
    let copied = if matches!(element, IrType::DynamicArray { .. }) {
      // Recurse through the inner descriptor's address so an owning innermost
      // element (text in a nested array) is copied too, never aliased.
      self.emit_dynamic_array_deep_copy_guarded(source_address, &element, &frames)
    } else {
      let value = self.builder.load(source_address, element.clone());
      self.emit_owned_value_copy_guarded(value, &element, &frames)
    };
    let destination_address = self
      .builder
      .add(destination_payload, offset, IrType::raw_ptr());
    self.builder.store(copied, destination_address);
    let index = self.builder.load(counter, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, counter);
    self.builder.br(condition);

    self.builder.position_at(exit);
    let mut destination_words = words;
    destination_words[0] = destination_payload;
    self
      .builder
      .build_dynamic_array_value(array_type.clone(), destination_words)
  }

  /// Deep-copy an in-register value, recursing through dynamic-array fields
  /// with `emit_dynamic_array_deep_copy` so an owning element type (`text`, a
  /// nested array, a struct with an owning field) is copied element by element
  /// instead of being aliased (LDP-0003 §3.1.1).
  ///
  /// The interpreter's `DeepCopy` copies a descriptor's payload word by word,
  /// which is complete only for a scalar element type; when an aggregate holds
  /// a descriptor field, the type-directed copy has to happen here.
  fn emit_owned_value_copy(&mut self, value: ValueId, ty: &IrType) -> ValueId {
    let frames = self.copy_frames.clone();
    self.emit_owned_value_copy_guarded(value, ty, &frames)
  }

  /// [`Self::emit_owned_value_copy`] carrying the enclosing partial copies, so a
  /// failing `text` / `binary` copy releases them before the abort — the same
  /// cleanup the array-payload allocation runs (LDP-0003 Annex B).
  fn emit_owned_value_copy_guarded(
    &mut self,
    value: ValueId,
    ty: &IrType,
    cleanup: &[CopyCleanup],
  ) -> ValueId {
    match ty {
      IrType::DynamicArray { .. } => self.emit_dynamic_array_deep_copy_guarded(value, ty, cleanup),
      // A lexicon copy goes through `LexiconCopy`, which carries the value type
      // and allocates fresh entry and index buffers (LDP-0005 §3.7.3). The
      // instruction takes a descriptor-slot pointer, so a descriptor held in a
      // register is spilled to a temporary slot first.
      IrType::Lexicon {
        value: value_ty, ..
      } => {
        let container = if matches!(self.get_value_type(value), IrType::Ptr(_)) {
          value
        } else {
          let slot = self.builder.alloca(ty.clone());
          self.builder.store(value, slot);
          slot
        };
        self.builder.lexicon_copy(container, (**value_ty).clone())
      }
      IrType::Optional(inner) if self.type_owns_heap_data(inner) => {
        self.emit_optional_deep_copy_guarded(value, inner, cleanup)
      }
      IrType::Struct { name } if name == "text" || name == "binary" => {
        self.emit_checked_bytes_copy(value, name, cleanup)
      }
      // An enum value's field list depends on its **active variant**, so the
      // copy dispatches on the discriminant and rebuilds the variant, exactly as
      // the destructor does (T-044). Keeping it compiled lets a failing payload
      // copy run the enclosing cleanup chain (LDP-0003 Annex B).
      IrType::Struct { name } if self.enum_variants.contains_key(name) => {
        let cases: EnumVariantFields = self
          .enum_variant_payload_fields(name)
          .into_iter()
          .map(|(variant, index, fields)| {
            let owning = fields
              .iter()
              .filter(|(_, field_ty)| self.type_owns_heap_data(field_ty))
              .cloned()
              .collect::<Vec<_>>();
            (variant, index, owning)
          })
          .filter(|(_, _, owning)| !owning.is_empty())
          .collect();
        if cases.is_empty() {
          // No variant owns a buffer, so the word copy is complete.
          return self.builder.deep_copy(value, ty.clone());
        }

        let enum_type = IrType::struct_ref(name);
        let slot = self.builder.alloca(enum_type.clone());
        self.builder.store(value, slot);
        let disc = self
          .builder
          .extract_field(value, name.as_str(), 0u32, IrType::I64);
        let done = self.builder.create_block("copy.enum.done");
        for (variant, index, owning) in cases {
          let variant_ty = format!("{name}__{variant}");
          let index_value = self.builder.const_int(IrType::I64, index as i64);
          let is_this = self.builder.eq(disc, index_value);
          let case = self.builder.create_block(format!("copy.enum.{variant}"));
          let next = self
            .builder
            .create_block(format!("copy.enum.{variant}.next"));
          self.builder.cond_br(is_this, case, next);
          self.builder.position_at(case);

          let all_fields: Vec<(u32, IrType)> = match self.builder.module().struct_def(&variant_ty) {
            Some(def) => def
              .fields
              .iter()
              .enumerate()
              .map(|(position, (_, field_ty))| (position as u32, field_ty.clone()))
              .collect(),
            None => ice!("no struct definition for '{variant_ty}' while copying an enum"),
          };
          let variant_value = self.builder.load(slot, IrType::struct_ref(&variant_ty));
          let mut frames = cleanup.to_vec();
          let mut rebuilt = Vec::with_capacity(all_fields.len());
          for (field_index, field_ty) in all_fields {
            let field =
              self
                .builder
                .extract_field(variant_value, &variant_ty, field_index, field_ty.clone());
            if owning.iter().any(|(owned, _)| *owned == field_index) {
              let copied = self.emit_owned_value_copy_guarded(field, &field_ty, &frames);
              frames.push(CopyCleanup::Value {
                value: copied,
                ty: field_ty.clone(),
              });
              rebuilt.push(copied);
            } else {
              rebuilt.push(field);
            }
          }
          let copied = self.builder.build_struct_value(&variant_ty, rebuilt);
          self.builder.store(copied, slot);
          self.builder.br(done);
          self.builder.position_at(next);
        }
        self.builder.br(done);
        self.builder.position_at(done);
        self.builder.load(slot, enum_type)
      }
      IrType::Struct { name } => {
        let fields: Vec<(String, IrType)> = match self.builder.module().struct_def(name) {
          Some(def) => def.fields.clone(),
          None => ice!("no struct definition for '{name}' while copying its value"),
        };
        let mut copied = Vec::with_capacity(fields.len());
        // A field copied earlier must be released if a later field's copy
        // fails, so each owning field joins the cleanup chain before the next
        // one is attempted (LDP-0003 Annex B).
        let mut frames = cleanup.to_vec();
        for (index, (_, field_ty)) in fields.iter().enumerate() {
          let field = self
            .builder
            .extract_field(value, name, index as u32, field_ty.clone());
          let copied_field = self.emit_owned_value_copy_guarded(field, field_ty, &frames);
          if self.type_owns_heap_data(field_ty) {
            frames.push(CopyCleanup::Value {
              value: copied_field,
              ty: field_ty.clone(),
            });
          }
          copied.push(copied_field);
        }
        self.builder.build_struct_value(name, copied)
      }
      _ => self.builder.deep_copy(value, ty.clone()),
    }
  }

  /// Deep-copy a `text` / `binary` value into a **fresh, checked** buffer.
  ///
  /// `DeepCopy` allocates inside the interpreter, where an allocation failure
  /// cannot run the enclosing partial-copy cleanup. Spelling the copy out —
  /// allocate, copy the bytes, terminate, rebuild the value — makes it a
  /// compiled check, so a failure releases `cleanup` before the abort and
  /// `--alloc-fail-at` can reach it (LDP-0003 Annex B, Z3.17).
  fn emit_checked_bytes_copy(
    &mut self,
    value: ValueId,
    name: &str,
    cleanup: &[CopyCleanup],
  ) -> ValueId {
    let is_text = name == "text";
    let source = self
      .builder
      .extract_field(value, name, 0, IrType::raw_ptr());
    let bytes = self.builder.extract_field(value, name, 1, IrType::U64);
    let chars = is_text.then(|| self.builder.extract_field(value, name, 2, IrType::U64));

    let zero = self.builder.const_uint(IrType::U64, 0);
    let one = self.builder.const_uint(IrType::U64, 1);
    // `text` is null-terminated at `ptr[bytes]` (ABI §3); `binary` is exact.
    let total = if is_text {
      self.builder.add(bytes, one, IrType::U64)
    } else {
      bytes
    };
    let operation = format!("copying a {name} value");
    let allocation = match self.emit_checked_alloc_at(total, &operation, None, 0, 0, cleanup) {
      Ok(allocation) => allocation,
      // The only failure is a module without `__lale_malloc_u64`, which every
      // module that owns heap data declares.
      Err(error) => ice!("cannot allocate a {name} copy: {error}"),
    };

    // Byte-by-byte: the IR carries no memcpy an arbitrary module is guaranteed to
    // define, and this keeps the copy self-contained.
    let counter = self.builder.alloca(IrType::U64);
    self.builder.store(zero, counter);
    let condition = self.builder.create_block("bytescopy.cond");
    let body = self.builder.create_block("bytescopy.body");
    let exit = self.builder.create_block("bytescopy.exit");
    self.builder.br(condition);

    self.builder.position_at(condition);
    let index = self.builder.load(counter, IrType::U64);
    let more = self.builder.lt(index, bytes);
    self.builder.cond_br(more, body, exit);

    self.builder.position_at(body);
    let index = self.builder.load(counter, IrType::U64);
    let source_address = self.builder.add(source, index, IrType::raw_ptr());
    let byte = self.builder.load(source_address, IrType::U8);
    let index = self.builder.load(counter, IrType::U64);
    let destination_address = self.builder.add(allocation, index, IrType::raw_ptr());
    self.builder.store(byte, destination_address);
    let index = self.builder.load(counter, IrType::U64);
    let next = self.builder.add(index, one, IrType::U64);
    self.builder.store(next, counter);
    self.builder.br(condition);

    self.builder.position_at(exit);
    if is_text {
      let end = self.builder.add(allocation, bytes, IrType::raw_ptr());
      let terminator = self.builder.const_uint(IrType::U8, 0);
      self.builder.store(terminator, end);
    }

    let mut copied = vec![allocation, bytes];
    if let Some(chars) = chars {
      copied.push(chars);
    }
    self.builder.build_struct_value(name, copied)
  }

  /// Clear a descriptor in place so it denotes the zero-product shape: a null
  /// `ptr` and zero extents. Used when a returned local's payload transfers to
  /// the caller — the slot is dead from that point on, and a fully cleared
  /// descriptor keeps every later destructor (and its element loop) a no-op.
  fn emit_dynamic_array_clear_descriptor(&mut self, descriptor: ValueId, rank: u64) {
    let fields = match crate::ir::dynamic_array_descriptor_fields(rank) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank {rank}"),
    };
    let null = self.builder.const_null();
    let zero = self.builder.const_uint(IrType::U64, 0);
    for field in fields {
      let address = self.add_descriptor_offset(descriptor, field.offset);
      if field.name == "ptr" {
        self.builder.store(null, address);
      } else {
        self.builder.store(zero, address);
      }
    }
  }

  /// Load the live element count (product of the extent words) from a descriptor
  /// address, as `i64`.
  ///
  /// Destructors read descriptors that may still be in their initial, zeroed
  /// state (a loop body's `var` slot before its first construction), where the
  /// memory model materialises an unset word as a plain integer. Loading the
  /// extents as `i64` keeps the count comparable in the same value space as the
  /// loop counter, so a zeroed descriptor never needs an integer variant
  /// conversion it cannot express.
  fn load_dynamic_array_count_i64(&mut self, descriptor: ValueId, rank: u64) -> ValueId {
    let fields = match crate::ir::dynamic_array_descriptor_fields(rank) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank {rank}"),
    };
    let mut count: Option<ValueId> = None;
    for field in fields
      .iter()
      .filter(|field| field.name == "count" || field.name.starts_with("count_"))
    {
      let address = self.add_descriptor_offset(descriptor, field.offset);
      let word = self.builder.load(address, IrType::I64);
      count = Some(match count {
        None => word,
        Some(product) => self.builder.mul(product, word, IrType::I64),
      });
    }
    match count {
      Some(count) => count,
      None => ice!("dynamic-array descriptor for rank {rank} has no count field"),
    }
  }

  /// Emit a run-time abort: write `message` to stderr, then exit with code 1.
  ///
  /// This is the same two-call shape `assert` uses outside a test case, so the
  /// failure is real IR and an AOT backend produces it identically — no
  /// interpreter-only path is involved.
  fn emit_runtime_abort(&mut self, message: &str) {
    let text = self.builder.const_string(message.to_string());
    let ptr = self.builder.text_get_ptr(text);
    let length = self.builder.text_get_bytes(text);
    let fd = self.builder.const_int(IrType::I32, 2);
    self
      .builder
      .call_named("write", vec![fd, ptr, length], IrType::I64);
    let code = self.builder.const_int(IrType::I32, 1);
    self.builder.call_void_named("__lale_exit", vec![code]);
  }

  /// Copy an owning array value into an `inline` field's own bytes:
  /// `s.values = other` (LDP-0003 §3.2.1).
  ///
  /// The right side is evaluated once. Its element count is checked against the
  /// declared extent product **before** any element is written, so a mismatch
  /// aborts with the field untouched. Inline element types own nothing in 1.0.0
  /// (§3.2.4), so the copy is element-wise and shallow. A value the statement
  /// owns — a literal, or an rvalue such as `copy of s2.values` — is released
  /// after the copy; a borrowed origin is left alone.
  fn emit_inline_field_whole_assignment(
    &mut self,
    field_address: ValueId,
    field_ir: &IrType,
    dynamic_type: &IrType,
    field_name: &str,
    value: &Expr,
    location: &SourceLocation,
  ) -> CompileResult<()> {
    let IrType::DynamicArray { element, rank } = dynamic_type else {
      return Err(CompileError::Generic(format!(
        "an inline field copy needs an array type, got '{dynamic_type}'"
      )));
    };
    let dims = Self::array_dimensions_from_ir_type(field_ir);
    let expected: u64 = dims.iter().map(|extent| *extent as u64).product();

    // The source descriptor's address: a named array, an element, a reference,
    // a `.dimensions` result (borrowed), or a materialised rvalue.
    let (source_address, owned_source) = match self.dynamic_array_storage(value)? {
      Some((address, _storage_type)) => (address, false),
      None => {
        let owned = self.generate_owned_dynamic_array_value(value, dynamic_type)?;
        let slot = self.builder.alloca(dynamic_type.clone());
        self.builder.store(owned, slot);
        (slot, true)
      }
    };

    let source_count = self.load_dynamic_array_count_i64(source_address, *rank);
    let expected_value = self.builder.const_int(IrType::I64, expected as i64);
    let mismatched = self.builder.ne(source_count, expected_value);
    let fail_block = self.builder.create_block("inline.field.shape.fail");
    let copy_block = self.builder.create_block("inline.field.shape.ok");
    self.builder.cond_br(mismatched, fail_block, copy_block);

    self.builder.position_at(fail_block);
    let description = if dims.len() > 1 {
      let rendered = dims
        .iter()
        .map(|extent| extent.to_string())
        .collect::<Vec<_>>()
        .join(" by ");
      format!("{rendered} elements")
    } else {
      format!("{expected} element(s)")
    };
    self.emit_runtime_abort(&format!(
      "ERROR at {}:{}:{}: inline field '{field_name}' declares {description}, but the assigned \
       array has a different element count",
      location.source_file, location.line, location.col
    ));

    self.builder.position_at(copy_block);
    let fields = match crate::ir::dynamic_array_descriptor_fields(*rank) {
      Some(fields) => fields,
      None => ice!("no dynamic-array descriptor layout for rank {rank}"),
    };
    let ptr_offset = match fields.iter().find(|field| field.name == "ptr") {
      Some(field) => field.offset,
      None => ice!("dynamic-array descriptor for rank {rank} has no 'ptr' field"),
    };
    let payload_address = self.add_descriptor_offset(source_address, ptr_offset);
    let payload = self.builder.load(payload_address, IrType::raw_ptr());

    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      ice!("cannot copy elements of '{element}': element size {element_size} is not positive");
    }
    let counter = self.builder.alloca(IrType::I64);
    let zero = self.builder.const_int(IrType::I64, 0);
    self.builder.store(zero, counter);
    let one = self.builder.const_int(IrType::I64, 1);
    let stride = self.builder.const_int(IrType::I64, element_size);

    let condition = self.builder.create_block("inline.field.copy.cond");
    let body = self.builder.create_block("inline.field.copy.body");
    let exit = self.builder.create_block("inline.field.copy.exit");
    self.builder.br(condition);

    self.builder.position_at(condition);
    let index = self.builder.load(counter, IrType::I64);
    let more = self.builder.lt(index, expected_value);
    self.builder.cond_br(more, body, exit);

    self.builder.position_at(body);
    let index = self.builder.load(counter, IrType::I64);
    let offset = self.builder.mul(index, stride, IrType::I64);
    let source_element = self.builder.add(payload, offset, IrType::raw_ptr());
    let element_value = self.builder.load(source_element, element.as_ref().clone());
    let destination = self.builder.add(field_address, offset, IrType::raw_ptr());
    self.builder.store(element_value, destination);
    let index = self.builder.load(counter, IrType::I64);
    let next = self.builder.add(index, one, IrType::I64);
    self.builder.store(next, counter);
    self.builder.br(condition);

    self.builder.position_at(exit);

    if owned_source {
      self.emit_dynamic_array_destroy(source_address, dynamic_type.clone());
    }
    Ok(())
  }

  /// Whether a value of this type owns heap data of its own.
  ///
  /// Ownership matters in two places. A dynamic array's element type owns
  /// buffers when it needs per-element copy and destruction (LDP-0003
  /// §3.1.2): `text`, `binary`, a struct with an owning field, a nested array, an
  /// owning optional, or a vector with an owning component. A returned local
  /// of such a type hands its buffers to the caller instead of letting the
  /// frame cleanup free them (LDP-0003 §3.1.2). A scalar-only struct, a scalar
  /// optional, or a scalar aggregate owns nothing and is safe under a word-level
  /// buffer copy/destroy.
  fn type_owns_heap_data(&self, ty: &IrType) -> bool {
    match ty {
      IrType::DynamicArray { .. } => true,
      // A lexicon owns its entry and index buffers (LDP-0005 §3.7).
      IrType::Lexicon { .. } => true,
      IrType::Struct { name } => {
        if name == "text" || name == "binary" {
          return true;
        }
        // See `type_owns_dynamic_array`: an enum's ownership is a property of its
        // variants, not of its word slot (T-044).
        if self.enum_variants.contains_key(name) {
          return self
            .enum_variant_payload_fields(name)
            .iter()
            .any(|(_, _, fields)| {
              fields
                .iter()
                .any(|(_, field_ty)| self.type_owns_heap_data(field_ty))
            });
        }
        self.builder.module().struct_def(name).is_some_and(|def| {
          def
            .fields
            .iter()
            .any(|(_, field_ty)| self.type_owns_heap_data(field_ty))
        })
      }
      IrType::Optional(inner) => self.type_owns_heap_data(inner),
      IrType::Array { element, .. } => self.type_owns_heap_data(element),
      _ => false,
    }
  }

  /// Where a returned dynamic array's payload lives.
  ///
  /// A local (or a by-value parameter copy) transfers to the caller. A global —
  /// including an imported global — is shared storage, so the return copies it.
  /// Anything else is an rvalue this frame already owns and moves out as-is.
  fn dynamic_array_return_source(&mut self, expr: &Expr) -> DynamicArrayReturnSource {
    match expr {
      Expr::Identifier(id) if id.path.len() == 1 => {
        let name = id.name();
        if let Some(info) = self.lookup_var(name) {
          if matches!(info.var_type, IrType::DynamicArray { .. }) {
            return match info.global_id {
              Some(_) => DynamicArrayReturnSource::Global,
              // A switch payload binding views the enum's payload; the enum keeps
              // it, so the return copies (T-044).
              None if self.borrowed_bindings.contains(&info.allocation) => {
                DynamicArrayReturnSource::Borrowed
              }
              None => DynamicArrayReturnSource::Local(info.allocation),
            };
          }
          return DynamicArrayReturnSource::OwnedRvalue;
        }
        // Not in scope: an imported global of array type is shared storage, so
        // it is copied, never moved-from.
        if self.lookup_imported_global(name).is_some() {
          return DynamicArrayReturnSource::Global;
        }
        DynamicArrayReturnSource::OwnedRvalue
      }
      Expr::Grouped(inner) => self.dynamic_array_return_source(inner),
      // `.dimensions` builds a fresh owning array, so returning it transfers its
      // payload. Every other member access and every index reaches a value owned
      // by its container, so the return copies rather than moving the container's
      // payload (LDP-0003 §3.1.2).
      Expr::MemberAccess(access)
        if access.member.node == "dimensions"
          && is_array_type_str(Self::effective_type_spelling(
            &self.lookup_expr_type(&access.object),
          )) =>
      {
        DynamicArrayReturnSource::OwnedRvalue
      }
      Expr::ArrayIndex(_) | Expr::MemberAccess(_) => DynamicArrayReturnSource::Borrowed,
      // `value of o` reads the payload out of a stored optional, so the
      // descriptor still belongs to `o`; a temporary optional's payload is
      // already an independent copy (`ValueOf` copies it).
      Expr::Unary(un) if matches!(un.operator, UnaryOp::ValueOf) => {
        if Self::expr_is_owned_place(&un.operand) {
          DynamicArrayReturnSource::Borrowed
        } else {
          DynamicArrayReturnSource::OwnedRvalue
        }
      }
      _ => DynamicArrayReturnSource::OwnedRvalue,
    }
  }

  /// Element and rank of an array value, reading through a reference
  /// (LDP-0003 §3.1.4). `None` for every other type.
  fn array_view(ty: &IrType) -> Option<(&IrType, u64)> {
    ty.dynamic_array_element_and_rank()
  }

  /// The IR type of a dynamic-array operand used as an index target (or read as
  /// an array value).
  ///
  /// A variable (local or global), a reference to an array, a **partial** index
  /// that lands on a rectangular row or plane (LDP-0003 §2.1.7), or a stored
  /// inner array (`rows[1]` of a jagged array). A call result is not storage: it
  /// is materialised by `dynamic_array_operand_storage` when code is generated
  /// for it.
  fn dynamic_array_operand_type(&self, expr: &Expr) -> Option<IrType> {
    match expr {
      Expr::Identifier(id) => {
        let info = self.lookup_var(id.name())?;
        let ty = match &info.var_type {
          IrType::Reference { target } => target.as_ref().clone(),
          other => other.clone(),
        };
        matches!(ty, IrType::DynamicArray { .. }).then_some(ty)
      }
      Expr::Grouped(inner) => self.dynamic_array_operand_type(inner),
      Expr::ArrayIndex(index) => {
        let base = self.dynamic_array_operand_type(&index.array)?;
        let ty = Self::index_type_after_indices(&base, index.indices.len())?;
        matches!(ty, IrType::DynamicArray { .. }).then_some(ty)
      }
      Expr::MemberAccess(_) => {
        // A reference-typed field reads as its target array without a copy
        // (LDP-0003 §3.1.4). Owning array fields stay gated in semantic
        // analysis, so only the reference spelling reaches here.
        let type_str = self.lookup_expr_type(expr);
        if type_str.is_empty() || type_str == "unknown" {
          return None;
        }
        let ty = self.type_string_to_ir_type(&type_str);
        let target = match ty {
          IrType::Reference { target } => *target,
          other => other,
        };
        matches!(target, IrType::DynamicArray { .. }).then_some(target)
      }
      _ => None,
    }
  }

  /// The IR type reached by applying `index_count` indices to `ty`.
  ///
  /// A rectangular layer indexed partially leaves a lower-rank array of the same
  /// element type; a full layer descends into the element and continues with any
  /// remaining indices. Returns `None` when an index is applied past a scalar.
  fn index_type_after_indices(ty: &IrType, index_count: usize) -> Option<IrType> {
    let mut ty = ty.clone();
    let mut remaining = index_count;
    while remaining > 0 {
      let IrType::DynamicArray { element, rank } = ty else {
        return None;
      };
      let rank = rank as usize;
      if remaining < rank {
        return Some(IrType::dynamic_array(
          (*element).clone(),
          (rank - remaining) as u64,
        ));
      }
      remaining -= rank;
      ty = *element;
    }
    Some(ty)
  }

  /// Walk a chain of indices over one or more dynamic-array layers.
  ///
  /// `descriptor` is the outermost descriptor's address. Each layer consumes its
  /// own rank of indices, with a per-dimension bounds check. Consuming **fewer**
  /// than the rank is a rectangular partial index: `m[i]` designates the stored
  /// row or plane (LDP-0003 §2.1.7), so a borrowed rank-reduced descriptor is
  /// synthesised in a frame slot — its `ptr` points into the origin's payload
  /// and it owns nothing. A full layer descends into the element and continues
  /// when further indices remain; only a nested (jagged) element type can be
  /// indexed again. The result is the address and type of the denoted value: a
  /// scalar address for a full index, or a `DynamicArray` for a partial index.
  fn dynamic_array_index_walk(
    &mut self,
    descriptor: ValueId,
    array_type: &IrType,
    indices: &[Expr],
    location: &SourceLocation,
  ) -> CompileResult<(ValueId, IrType)> {
    let mut current = descriptor;
    let mut current_type = array_type.clone();
    let mut consumed = 0usize;
    while consumed < indices.len() {
      let IrType::DynamicArray { element, rank } = &current_type else {
        return Err(CompileError::Generic(format!(
          "`[...]` was applied past the innermost element type '{current_type}'"
        )));
      };
      let element = (**element).clone();
      let rank = *rank;
      let remaining = indices.len() - consumed;
      if (remaining as u64) < rank {
        let mut index_values = Vec::with_capacity(remaining);
        for index_expr in &indices[consumed..] {
          index_values
            .push(self.try_generate_expr_with_resolved_type(index_expr, Some(&IrType::I64))?);
        }
        return self.dynamic_array_partial_descriptor(
          current,
          &element,
          rank,
          &index_values,
          location,
        );
      }
      let mut index_values = Vec::with_capacity(rank as usize);
      for index_expr in &indices[consumed..consumed + rank as usize] {
        index_values
          .push(self.try_generate_expr_with_resolved_type(index_expr, Some(&IrType::I64))?);
      }
      let address = self.dynamic_array_element_address_values(
        current,
        &element,
        rank,
        &index_values,
        location,
      )?;
      consumed += rank as usize;
      current_type = element;
      current = address;
    }
    Ok((current, current_type))
  }

  /// Check one index of a rectangular access, naming the whole shape.
  ///
  /// The failure prints the consumed indices as a list and every dimension of
  /// the origin, so `m[2][5]` on a `3 by 4` matrix reports
  /// `index=[2, 5], dimensions=[3, 4]` rather than the bare extent it compared
  /// against (LDP-0003 §2.1.4, Z2.04).
  fn emit_index_list_bounds_check(
    &mut self,
    index: ValueId,
    extent: ValueId,
    indices: &[ValueId],
    dimensions: &[ValueId],
    location: &SourceLocation,
  ) {
    use crate::ir::RenderPart;
    let mut parts = vec![RenderPart::Text(format!(
      "ERROR at {}:{}:{}: array index out of bounds (index=[",
      location.source_file, location.line, location.col
    ))];
    for (position, value) in indices.iter().enumerate() {
      if position > 0 {
        parts.push(RenderPart::Text(", ".to_string()));
      }
      parts.push(RenderPart::Value(*value));
    }
    parts.push(RenderPart::Text("], dimensions=[".to_string()));
    for (position, value) in dimensions.iter().enumerate() {
      if position > 0 {
        parts.push(RenderPart::Text(", ".to_string()));
      }
      parts.push(RenderPart::Value(*value));
    }
    parts.push(RenderPart::Text("])".to_string()));
    self.builder.bounds_check_with_parts(index, extent, parts);
  }

  /// Synthesise a borrowed descriptor for a rectangular partial index.
  ///
  /// `m[i]` on a `2D array of T` designates the stored row: one contiguous block
  /// inside the origin's payload (LDP-0003 §2.1.7). The result is a rank-reduced
  /// descriptor whose `ptr` is the row/plane start and whose extents are the
  /// origin's remaining `count_i` words. It owns nothing — the payload belongs
  /// to the origin — so it is never registered as a statement temporary and must
  /// never be destroyed. A rank-1 result reports the synthetic
  /// `capacity == count` (§3.5.3).
  fn dynamic_array_partial_descriptor(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    rank: u64,
    index_values: &[ValueId],
    location: &SourceLocation,
  ) -> CompileResult<(ValueId, IrType)> {
    let consumed = index_values.len() as u64;
    if consumed == 0 || consumed >= rank {
      return Err(CompileError::Generic(format!(
        "a partial index of a {rank}D array must consume 1..{rank} indices, got {consumed}"
      )));
    }
    let fields = crate::ir::dynamic_array_descriptor_fields(rank).ok_or_else(|| {
      CompileError::Generic(format!(
        "no dynamic-array descriptor layout for rank {rank}"
      ))
    })?;
    let field_offset = |name: &str| -> CompileResult<u64> {
      fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.offset)
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic-array descriptor for rank {rank} has no '{name}' field"
          ))
        })
    };
    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot index a dynamic array of '{element}': the element size is not positive"
      )));
    }

    // Every extent is loaded once: the bounds diagnostic below names the whole
    // shape, and the offset and stride arithmetic reuse the same words.
    let mut counts: Vec<ValueId> = Vec::with_capacity(rank as usize);
    for dimension in 1..=rank {
      let count_field = format!("count_{dimension}");
      let count_address = self.add_descriptor_offset(descriptor, field_offset(&count_field)?);
      counts.push(self.builder.load(count_address, IrType::U64));
    }

    // Offset of the sub-block start, in elements: the row-major position of the
    // consumed indices, scaled by the product of the remaining extents.
    let mut offset: Option<ValueId> = None;
    for (dimension, index_val) in index_values.iter().enumerate() {
      let count = counts[dimension];
      self.emit_index_list_bounds_check(*index_val, count, index_values, &counts, location);
      let index_i64 = self.index_value_as_i64(*index_val)?;
      let one = self.builder.const_int(IrType::I64, 1);
      let zero_based = self.builder.sub(index_i64, one, IrType::I64);
      offset = Some(match offset {
        None => zero_based,
        Some(accumulated) => {
          let count_i64 = self.builder.bitcast(count, IrType::I64);
          let scaled = self.builder.mul(accumulated, count_i64, IrType::I64);
          self.builder.add(scaled, zero_based, IrType::I64)
        }
      });
    }
    let offset = match offset {
      Some(offset) => offset,
      None => {
        return Err(CompileError::Generic(
          "a partial index requires at least one index".to_string(),
        ));
      }
    };

    let mut remaining_extents = Vec::with_capacity((rank - consumed) as usize);
    let mut stride: Option<ValueId> = None;
    for dimension in (consumed + 1)..=rank {
      let count = counts[(dimension - 1) as usize];
      remaining_extents.push(count);
      stride = Some(match stride {
        None => count,
        Some(product) => self.builder.mul(product, count, IrType::U64),
      });
    }
    let stride = match stride {
      Some(stride) => stride,
      None => {
        return Err(CompileError::Generic(
          "a partial index must leave at least one dimension".to_string(),
        ));
      }
    };
    let stride_i64 = self.builder.bitcast(stride, IrType::I64);
    let start_element = self.builder.mul(offset, stride_i64, IrType::I64);
    let size = self.builder.const_int(IrType::I64, element_size);
    let byte_offset = self.builder.mul(start_element, size, IrType::I64);
    let payload_address = self.add_descriptor_offset(descriptor, field_offset("ptr")?);
    let payload = self.builder.load(payload_address, IrType::raw_ptr());
    // A zero-product origin (or a zero remaining extent) has no elements to
    // address; adding a byte offset to a null `ptr` is not a pointer operation.
    // Keep the sub-block start null in that case, so an empty row stays an empty
    // row (LDP-0003 §2.1.7). The check uses the extent product, which is always
    // an integer, so it never compares a pointer with a null value.
    let start_slot = self.builder.alloca(IrType::raw_ptr());
    let zero_extent = self.builder.const_uint(IrType::U64, 0);
    let is_empty = self.builder.eq(stride, zero_extent);
    let null_block = self.builder.create_block("dynpartial.null");
    let add_block = self.builder.create_block("dynpartial.add");
    let merge_block = self.builder.create_block("dynpartial.merge");
    self.builder.cond_br(is_empty, null_block, add_block);
    self.builder.position_at(null_block);
    let null = self.builder.const_null();
    self.builder.store(null, start_slot);
    self.builder.br(merge_block);
    self.builder.position_at(add_block);
    let computed = self.builder.add(payload, byte_offset, IrType::raw_ptr());
    self.builder.store(computed, start_slot);
    self.builder.br(merge_block);
    self.builder.position_at(merge_block);
    let start = self.builder.load(start_slot, IrType::raw_ptr());

    let partial_rank = rank - consumed;
    let partial_type = IrType::dynamic_array(element.clone(), partial_rank);
    let slot = self.builder.alloca(partial_type.clone());
    let partial_fields =
      crate::ir::dynamic_array_descriptor_fields(partial_rank).ok_or_else(|| {
        CompileError::Generic(format!(
          "no dynamic-array descriptor layout for rank {partial_rank}"
        ))
      })?;
    let partial_offset = |name: &str| -> CompileResult<u64> {
      partial_fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.offset)
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic-array descriptor for rank {partial_rank} has no '{name}' field"
          ))
        })
    };
    self.builder.store(start, slot);
    let rank_word = self.builder.const_uint(IrType::U64, partial_rank);
    let rank_address = self.add_descriptor_offset(slot, partial_offset("rank")?);
    self.builder.store(rank_word, rank_address);
    if partial_rank == 1 {
      let count = remaining_extents[0];
      let count_address = self.add_descriptor_offset(slot, partial_offset("count")?);
      self.builder.store(count, count_address);
      let capacity_address = self.add_descriptor_offset(slot, partial_offset("capacity")?);
      self.builder.store(count, capacity_address);
    } else {
      for (dimension, extent) in remaining_extents.iter().enumerate() {
        let field = format!("count_{}", dimension + 1);
        let address = self.add_descriptor_offset(slot, partial_offset(&field)?);
        self.builder.store(*extent, address);
      }
    }
    Ok((slot, partial_type))
  }

  /// Address of an element from already-generated index values.
  ///
  /// `descriptor` is the address of the descriptor. Every dimension's index is
  /// checked against its live `count_i` word with the same 1-based bound the
  /// fixed-array path emits, then the row-major offset
  /// `((i1-1)*c2 + (i2-1))*c3 + ...` is scaled by the element size (LDP-0003
  /// §4.2.3/§4.2.4). A rank-1 array reduces to the previous
  /// `ptr + (index - 1) * sizeof(T)` form. This is the shared core of expression
  /// indexing, the jagged index walk, and the formatting loop, whose index is a
  /// runtime counter rather than a source expression.
  fn dynamic_array_element_address_values(
    &mut self,
    descriptor: ValueId,
    element: &IrType,
    rank: u64,
    index_values: &[ValueId],
    location: &SourceLocation,
  ) -> CompileResult<ValueId> {
    if index_values.len() as u64 != rank {
      return Err(CompileError::Generic(format!(
        "a {rank}D dynamic array takes exactly {rank} indices, got {}",
        index_values.len()
      )));
    }

    let fields = crate::ir::dynamic_array_descriptor_fields(rank).ok_or_else(|| {
      CompileError::Generic(format!(
        "no dynamic-array descriptor layout for rank {rank}"
      ))
    })?;
    let field_offset = |name: &str| -> CompileResult<u64> {
      fields
        .iter()
        .find(|field| field.name == name)
        .map(|field| field.offset)
        .ok_or_else(|| {
          CompileError::Generic(format!(
            "dynamic-array descriptor for rank {rank} has no '{name}' field"
          ))
        })
    };
    let ptr_offset = field_offset("ptr")?;

    let element_size = self.ir_type_size(element);
    if element_size <= 0 {
      return Err(CompileError::Generic(format!(
        "cannot index a dynamic array of '{element}': the element size is not positive"
      )));
    }

    // Load every extent once: a rectangular failure names the whole shape, and
    // the offset arithmetic below reuses the same words (LDP-0003 §2.1.4).
    let mut counts: Vec<ValueId> = Vec::with_capacity(rank as usize);
    for dimension in 1..=rank {
      let count_field = if rank == 1 {
        "count".to_string()
      } else {
        format!("count_{dimension}")
      };
      let count_offset = field_offset(&count_field)?;
      let count_addr = self.add_descriptor_offset(descriptor, count_offset);
      counts.push(self.builder.load(count_addr, IrType::U64));
    }

    // Row-major accumulation: offset = offset * count_i + (index_i - 1). The
    // count multiplied in at dimension i is that dimension's own extent, which
    // is exactly the stride of the dimension before it.
    let mut offset: Option<ValueId> = None;
    for (dimension, index_val) in index_values.iter().enumerate() {
      let count = counts[dimension];
      if rank == 1 {
        // Rank 1 keeps the pre-rectangular single-value diagnostic (§2.1.4).
        self.builder.bounds_check(
          *index_val,
          count,
          "array index out of bounds",
          location.source_file.clone(),
          location.line as i64,
          location.col as i64,
        );
      } else {
        self.emit_index_list_bounds_check(*index_val, count, index_values, &counts, location);
      }

      // Lale indexes from 1; memory is 0-based.
      let index_i64 = self.index_value_as_i64(*index_val)?;
      let one = self.builder.const_int(IrType::I64, 1);
      let zero_based = self.builder.sub(index_i64, one, IrType::I64);
      offset = Some(match offset {
        None => zero_based,
        Some(accumulated) => {
          let count_i64 = self.builder.bitcast(count, IrType::I64);
          let scaled = self.builder.mul(accumulated, count_i64, IrType::I64);
          self.builder.add(scaled, zero_based, IrType::I64)
        }
      });
    }
    let offset = offset.ok_or_else(|| {
      CompileError::Generic(format!(
        "indexing a {rank}D dynamic array requires at least one index"
      ))
    })?;

    let size = self.builder.const_int(IrType::I64, element_size);
    let byte_offset = self.builder.mul(offset, size, IrType::I64);

    let payload_addr = self.add_descriptor_offset(descriptor, ptr_offset);
    let payload = self.builder.load(payload_addr, IrType::raw_ptr());
    Ok(self.builder.add(payload, byte_offset, IrType::raw_ptr()))
  }

  /// Widen or reinterpret an integer index value as `i64`.
  ///
  /// Mirrors the conversions the fixed-array path applies before multiplying by
  /// the element size. A non-integer index is a semantic-analysis invariant
  /// violation, so it is a compile error rather than a silent default.
  fn index_value_as_i64(&mut self, value: ValueId) -> CompileResult<ValueId> {
    let ty = self.get_value_type(value);
    Ok(match ty {
      IrType::I64 => value,
      IrType::I32 | IrType::I16 | IrType::I8 => self.builder.sext(value, IrType::I64),
      IrType::U64 => self.builder.bitcast(value, IrType::I64),
      IrType::U32 => {
        let as_i32 = self.builder.bitcast(value, IrType::I32);
        self.builder.zext(as_i32, IrType::I64)
      }
      IrType::U16 => {
        let as_i16 = self.builder.bitcast(value, IrType::I16);
        self.builder.zext(as_i16, IrType::I64)
      }
      IrType::U8 => {
        let as_i8 = self.builder.bitcast(value, IrType::I8);
        self.builder.zext(as_i8, IrType::I64)
      }
      other => {
        return Err(CompileError::Generic(format!(
          "array index has non-integer type '{other}'"
        )));
      }
    })
  }

  /// Initialize an array allocation with values from an array literal.
  fn initialize_array_from_literal(
    &mut self,
    array_ptr: ValueId,
    array_type: &IrType,
    arr_lit: &ArrayLiteral,
  ) -> CompileResult<()> {
    // Handle fill pattern if present: [fill with value]
    if let Some(value_expr) = &arr_lit.fill {
      // Get element type for generating fill values
      let elem = if let IrType::Array { element, .. } = array_type {
        element.as_ref()
      } else {
        return Err("initialize_array_from_literal: expected Array type".into());
      };
      let value = self.generate_expr_with_resolved_type(value_expr, Some(elem));

      // Count comes from the array type annotation, not from the fill syntax.
      if let IrType::Array { element, size } = array_type {
        let elem_size = self.ir_type_size(element);
        for i in 0..*size {
          let offset = self.builder.const_int(IrType::I64, (i as i64) * elem_size);
          let elem_ptr = self.builder.add(array_ptr, offset, IrType::I64);
          self.builder.store(value, elem_ptr);
        }
      }
      return Ok(());
    }

    // Regular array literal: [e1, e2, e3, ...]
    if let IrType::Array { element, size } = array_type {
      let elem_size = self.ir_type_size(element);

      for (index, elem_expr) in arr_lit.elements.iter().enumerate() {
        if index >= *size as usize {
          break; // Don't write past the array bounds
        }

        // Calculate offset: index * element_size
        let offset_val = self
          .builder
          .const_int(IrType::I64, (index as i64) * elem_size);

        // Get pointer to element: array_ptr + offset
        let elem_ptr = self.builder.add(array_ptr, offset_val, IrType::I64);

        // Check if element is itself an array (nested array literal)
        if let IrType::Array { .. } = &**element {
          // For nested arrays, recursively initialize the element
          if let Expr::ArrayLiteral(inner_lit) = elem_expr {
            self.initialize_array_from_literal(elem_ptr, element, inner_lit)?;
          } else {
            // If not an array literal, generate and store as usual
            let elem_val = self.generate_expr_with_resolved_type(elem_expr, Some(element));
            self.builder.store(elem_val, elem_ptr);
          }
        } else {
          // For scalar elements, generate value and store
          let mut elem_val = self.generate_expr_with_resolved_type(elem_expr, Some(element));

          // Cast value to target element type if needed
          let val_type = self.get_value_type(elem_val);
          if val_type != **element {
            // For simple literals, we can just cast if the value represents a number
            if matches!(
              **element,
              IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64
            ) {
              // Cast unsigned literals to signed types as needed
              elem_val = self.builder.bitcast(elem_val, (**element).clone());
            }
          }

          // Store the element value
          self.builder.store(elem_val, elem_ptr);
        }
      }
    }

    Ok(())
  }

  /// Infer the array type from a nested array literal structure.
  /// For [[1,2], [3,4]], returns [2 x i32] (inner array type)
  fn infer_array_type_from_literal(&self, arr_lit: &ArrayLiteral) -> IrType {
    if arr_lit.elements.is_empty() {
      ice!(
        "infer_array_type_from_literal: an empty literal has no element type — semantic \
         analysis must supply the array type"
      );
    }

    if let Expr::ArrayLiteral(inner_lit) = &arr_lit.elements[0] {
      // Recursively infer for nested arrays
      let inner_type = self.infer_array_type_from_literal(inner_lit);
      IrType::array(inner_type, arr_lit.elements.len() as u64)
    } else {
      // Base case: scalar element type
      // Try to infer from first element
      match &arr_lit.elements[0] {
        Expr::IntLiteral(_) => IrType::array(IrType::I32, arr_lit.elements.len() as u64),
        Expr::UintLiteral(_) => IrType::array(IrType::U32, arr_lit.elements.len() as u64),
        Expr::FloatLiteral(_) => IrType::array(IrType::F64, arr_lit.elements.len() as u64),
        Expr::BoolLiteral(_) => IrType::array(IrType::Bool, arr_lit.elements.len() as u64),
        _ => ice!(
          "infer_array_type_from_literal: the first element is not a literal, so the element \
           type cannot be inferred — semantic analysis must supply the array type"
        ),
      }
    }
  }

  /// Generate code for an array literal expression.
  /// Returns a pointer to the array data.
  fn generate_array_literal(
    &mut self,
    arr_lit: &ArrayLiteral,
    resolved_type: Option<&IrType>,
  ) -> ValueId {
    // Handle fill pattern if present: [fill with value]
    if let Some(value_expr) = &arr_lit.fill {
      return self.generate_array_fill(value_expr, resolved_type);
    }

    // Regular array literal: [e1, e2, e3, ...]
    if arr_lit.elements.is_empty() {
      return self.builder.const_null();
    }

    // Determine the array element type:
    // 1. From resolved_type if it's an Array (preferred — carries type context)
    // 2. From the first element's type (fallback)
    let elem_type = if let Some(IrType::Array { element, .. }) = resolved_type {
      element.as_ref().clone()
    } else if let Expr::ArrayLiteral(inner_lit) = &arr_lit.elements[0] {
      self.infer_array_type_from_literal(inner_lit)
    } else {
      // For scalar elements, generate to get the type
      let first_elem = self.generate_expr_with_resolved_type(&arr_lit.elements[0], resolved_type);
      self.get_value_type(first_elem)
    };

    // Create an array type for the literal
    let array_size = arr_lit.elements.len() as u64;
    let array_type = IrType::array(elem_type, array_size);
    let array_type_copy = array_type.clone();

    // Allocate space for the array
    let array_ptr = self.builder.alloca_named(array_type, "array_literal");

    // Initialize the array. Semantic analysis has already validated the literal,
    // so a failure here indicates an internal IR-generation bug — crash loudly
    // rather than returning an uninitialized array.
    Self::unwrap_or_panic(
      self.initialize_array_from_literal(array_ptr, &array_type_copy, arr_lit),
      "array literal initialization",
    );

    // Return pointer to the array
    array_ptr
  }

  /// Generate code for fill pattern: [value fill count]
  fn generate_array_fill(&mut self, value_expr: &Expr, resolved_type: Option<&IrType>) -> ValueId {
    let Some(IrType::Array { element, size }) = resolved_type else {
      ice!(
        "generate_array_fill: a fill requires a resolved array type — semantic analysis must \
         supply it"
      );
    };
    let elem_type = element.as_ref().clone();
    let value = self.generate_expr_with_resolved_type(value_expr, Some(&elem_type));

    // Count comes from the resolved array type, not from the fill syntax.
    let count = *size;

    // Create array type
    let array_type = IrType::array(elem_type.clone(), count);

    // Allocate array
    let array_ptr = self.builder.alloca_named(array_type, "array_fill");

    // Initialize each element with the same value
    let elem_size = self.ir_type_size(&elem_type);
    for i in 0..count {
      let offset = self.builder.const_int(IrType::I64, (i as i64) * elem_size);
      let elem_ptr = self.builder.add(array_ptr, offset, IrType::I64);
      self.builder.store(value, elem_ptr);
    }

    array_ptr
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// A rendered dynamic-array type string must map back to the descriptor type
  /// rather than reaching the "unknown type" internal error (LDP-0003).
  #[test]
  fn dynamic_array_type_string_maps_to_descriptor_type() {
    let generator = IrGenerator::new("test");
    assert_eq!(
      generator.type_string_to_ir_type("array of i32"),
      IrType::dynamic_array(IrType::I32, 1)
    );
    assert_eq!(
      generator.type_string_to_ir_type("2D array of f64"),
      IrType::dynamic_array(IrType::F64, 2)
    );
    assert_eq!(
      generator.type_string_to_ir_type("array of array of i32"),
      IrType::dynamic_array(IrType::dynamic_array(IrType::I32, 1), 1)
    );
  }

  #[test]
  fn test_collect_stdlib_nonexistent_path() {
    let mut statements = Vec::new();
    let result = IrGenerator::collect_stdlib_modules_impl(
      std::path::Path::new("/nonexistent/path/to/stdlib.lale"),
      &mut statements,
      &mut std::collections::HashSet::new(),
    );
    assert!(result.is_err());
    let err = result.unwrap_err().to_string();
    assert!(
      err.contains("Cannot access stdlib path"),
      "Expected access error, got: {}",
      err
    );
  }

  #[test]
  fn test_collect_stdlib_valid_file() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("test.lale");
    std::fs::write(&file, "var x as i32 = 1\n").unwrap();

    let mut statements = Vec::new();
    let result = IrGenerator::collect_stdlib_modules_impl(
      &file,
      &mut statements,
      &mut std::collections::HashSet::new(),
    );
    assert!(result.is_ok(), "Expected success, got: {:?}", result.err());
  }
}
