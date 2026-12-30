//! Abstract Syntax Tree (AST) type definitions for the Lale programming language.
//!
//! This module defines the semantic structure of Lale programs. Each type
//! corresponds to a grammar construct (statements, expressions, types, etc.)
//! and provides a clean, typed representation for compiler passes.
//!
//! The AST is built from the pest parse tree by `ast::builder::build_program()`
//! and can be traversed using the `AstVisitor` trait.
//!
//! Note that the struct Program **is** the root of the AST.
//! We call it Program instead of AST, because it matches the program rule
//! in the grammar, which is the top-level rule.
//!
//! ## Location Tracking with `Spanned<T>`
//!
//! The AST uses the [`Spanned<T>`] wrapper type to associate source locations
//! with individual tokens and values. This provides:
//!
//! - **Type safety**: Location information is part of the type, making it
//!   impossible to forget tracking a location.
//! - **Consistency**: All located values use the same pattern.
//! - **Clarity**: `Spanned<String>` clearly indicates a string with location.
//!
//! ### When to use Spanned vs plain location field
//!
//! - Use `Spanned<T>` for individual tokens: identifiers, operators, literals
//! - Use plain `location: SourceLocation` for compound nodes that span multiple
//!   tokens (like the overall statement location)
//!
//! ## Symbol Table Linkage
//!
//! Function definitions (`FnDefStmt`) contain a `symbol_table` field that is
//! populated during semantic analysis. This links AST nodes directly to their
//! corresponding symbol information, enabling code generation without needing
//! to carry the semantic analyzer around.

use std::cell::RefCell;
use std::collections::HashMap;

// Re-export location types from parent module
pub use super::{SourceLocation, Spanned};

// ==================== SYMBOL TABLE TYPES ====================
// These types define the symbol table structure. They are defined here in ast.rs
// to allow FnDefStmt to reference SymbolTable without circular dependencies.
// The semantic_analyzer module re-exports these types.

/// Linkage determines symbol visibility across compilation units.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Linkage {
  /// Symbol is only visible within the current compilation unit.
  #[default]
  Internal,
  /// Symbol is imported from another compilation unit.
  Import,
  /// Symbol is exported to other compilation units.
  Export,
  /// Symbol is exported to **C** with the C ABI: its plain name is the C symbol
  /// name, and it is not part of the Lale module API (LDP-0003 §3.3).
  ExportC,
}

/// Visibility determines access control within the source code.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Visibility {
  /// Symbol is accessible from anywhere.
  #[default]
  Public,
  /// Symbol is only accessible within the defining module.
  Private,
}

/// Storage class determines how and where a variable is stored.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum StorageClass {
  /// Default single-threaded storage.
  #[default]
  Default,
  /// Thread-local storage (for future multi-threading support).
  ThreadLocal,
}

/// Distinguishes between variable and function symbols.
#[derive(Debug, Clone)]
pub enum SymbolKind {
  Variable,
  Parameter,
  Function,
  TypeDef,
}

/// A symbol entry in the symbol table.
#[derive(Debug, Clone)]
pub struct Symbol {
  pub source_location: SourceLocation,
  pub data_type: String,
  pub physical_unit: Option<String>,
  pub kind: SymbolKind,
  pub linkage: Linkage,
  pub visibility: Visibility,
  pub storage_class: StorageClass,
  pub is_definition: bool,
  pub is_initialized: bool,
  /// For pointers: the type that this pointer points to (if known).
  /// For non-pointers: None.
  /// Used for compile-time type checking of `unsafe bitcast value at ptr`.
  pub pointer_to_type: Option<String>,
  /// Module path where this symbol was defined (empty string for current file).
  pub module_path: String,
}

/// A symbol table mapping names to symbols.
pub type SymbolTable = HashMap<String, Symbol>;

// ==================== AST TYPES ====================

/// A complete Lale program.
///
/// The `global_symbol_table` field is populated during semantic analysis and contains
/// all global symbols (top-level variables and functions).
#[derive(Debug, Clone)]
pub struct Program {
  pub statements: Vec<Stmt>,
  pub location: SourceLocation,
  /// Global symbol table. Populated during semantic analysis.
  /// Uses RefCell to allow mutation during analysis while AST is borrowed immutably.
  pub global_symbol_table: RefCell<Option<SymbolTable>>,
}

/// Statement types in Lale.
#[derive(Debug, Clone)]
pub enum Stmt {
  /// Module use statement: `use all from std.math`
  Use(UseStmt),
  /// Type definition: `type Person ... end type`
  TypeDef(TypeDefStmt),
  /// Enum definition: `enum Shape Circle(f64) Point end enum`
  EnumDef(EnumDefStmt),
  /// Variable definition: `var x as u8 = 5`
  VarDef(VarDefStmt),
  /// Unsafe variable declaration: `unsafe decl x as u8`
  UnsafeDecl(UnsafeDeclStmt),
  /// Assignment to existing variable: `x = 5`
  Assign(AssignStmt),
  /// Lexicon insertion/overwrite: `key in lex = value`
  LexiconAssign(Box<LexiconAssignStmt>),
  /// Lexicon entry removal: `remove key from lex`
  LexiconRemove(LexiconRemoveStmt),
  /// Grow an owning array: `grow xs by 2 = [7, 8]`
  Grow(GrowStmt),
  /// Shrink an owning array: `shrink xs by 3`
  Shrink(ShrinkStmt),
  /// Compound assignment: `x += 5`
  CompoundAssign(CompoundAssignStmt),
  /// Assignment through a reference (`value at r = value`) or a raw pointer
  /// (`unsafe value at ptr = value`).
  ValueAtAssign(ValueAtAssignStmt),
  /// Function definition: `fn foo() returns nothing ... end fn`
  FnDef(FnDefStmt),
  /// Function signature (declaration without body)
  FnSignature(FnSignatureStmt),
  /// Function call as statement: `foo()`
  FnCall(FnCall),
  /// Indirect call through a function pointer: `call cb(args)`
  IndirectCall(IndirectCall),
  /// If statement: `if ... end if`
  If(IfStmt),
  /// Switch statement: exhaustive pattern matching over enums
  Switch(SwitchStmt),
  /// Loop statement: `loop ... end loop`
  Loop(Box<LoopStmt>),
  /// Return statement: `return expr`
  Return(ReturnStmt),
  /// Exit program statement: `exit program`
  ExitProgram(ExitProgramStmt),
  /// Exit loop statement: `exit loop`
  ExitLoop(ExitLoopStmt),
  /// Rewind statement: `rewind`
  Rewind(RewindStmt),
  /// Write to stdout: `write expr`
  Stdout(StdoutStmt),
  /// Write to stderr: `warn expr`
  Stderr(StderrStmt),
  /// Log output to stderr: `log expr`
  Log(LogStmt),
  /// Debug output to stderr: `debug expr`
  Debug(DebugStmt),
  /// Read from stdin: `read var`
  Stdin(StdinStmt),
  /// Compile-time if: `#if ... #end if`
  CtIf(CtIfStmt),
  /// Compile-time fail: `#fail "message"`
  CtFail(CtFailStmt),
  /// Compile-time warn: `#warn "message"`
  CtWarn(CtWarnStmt),
  /// Compile-time when: `#when ... #end when`
  CtWhen(CtWhenStmt),
  /// Compile-time match: `#match ... #end match`
  CtMatch(CtMatchStmt),
  /// Compile-time switch: `#switch ... #end switch`
  CtSwitch(CtSwitchStmt),
  Assert(AssertStmt),
  /// Documentation comment
  Doc(DocStmt),
  /// Regular comment
  Comment(CommentStmt),
  /// Add error to error stack: `add error expr`
  AddError(AddErrorStmt),
  /// Alert error messages: `alert error messages`
  AlertErrors(AlertErrorsStmt),
  /// Alert output: `alert expr`
  Alert(AlertStmt),
  /// When statement: one-sided action, no else
  When(WhenStmt),
  /// Match statement: conditional branching with multiple arms
  Match(MatchStmt),
  /// Move on: intentional no-op placeholder
  MoveOn(MoveOnStmt),
  /// Missing code: deferred implementation placeholder
  MissingCode(MissingCodeStmt),
  /// Release heap memory: `release ptr_expr`
  Release(ReleaseStmt),
  /// On-exit deferred statement: `on exit <stmt>`
  OnExit(OnExitStmt),
  /// Test suite: `test suite <name> ... end test suite`
  TestSuite(TestSuiteStmt),
}

/// Release statement: `release pointer_expr`
#[derive(Debug, Clone)]
pub struct ReleaseStmt {
  /// The pointer expression to release
  pub pointer: Expr,
  /// Location spanning the entire statement
  pub location: SourceLocation,
  /// Comments attached to this statement
  pub comments: AttachedComments,
}

/// On-exit statement: `on exit <deferred_stmt>`
#[derive(Debug, Clone)]
pub struct OnExitStmt {
  /// The statement to execute at function exit
  pub body: Box<Stmt>,
  /// Location spanning the entire statement
  pub location: SourceLocation,
}

/// Module use statement.
///
/// Imports symbols from another Lale module at compile time.
/// This is distinct from the `import` modifier which marks FFI/extern symbols.
///
/// # Example
///
/// ```lale
/// use all from std.math
/// use sin, cos from local.mymath.trigonometry
/// ```
#[derive(Debug, Clone)]
pub struct UseStmt {
  /// The dependency origin: `std` (installed stdlib) or `local` (source-relative).
  pub origin: Spanned<ModuleOrigin>,
  /// The module path within the origin, broken into segments.
  /// E.g. `local.mymath.trigonometry` -> origin `Local`, path ["mymath", "trigonometry"].
  pub path: Vec<Spanned<String>>,
  /// Imported symbol names.
  pub imports: UseImports,
  /// Location spanning the entire use statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// The dependency origin of a module path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleOrigin {
  /// The installed standard library (`use … from std.…`).
  Std,
  /// A filesystem module relative to the importing file (`use … from local.…`).
  Local,
}

/// Specifies which symbols to import from a module.
#[derive(Debug, Clone)]
pub enum UseImports {
  /// Import all exports: `use all from …`
  All,
  /// Import specific symbols: `use a, b, c from …`
  Named(Vec<Spanned<String>>),
}

impl UseImports {
  /// The imported symbol names (empty for `All`).
  pub fn names(&self) -> Vec<&str> {
    match self {
      UseImports::All => Vec::new(),
      UseImports::Named(names) => names.iter().map(|s| s.node.as_str()).collect(),
    }
  }
}

/// Type definition.
///
/// A type is a composite type that groups multiple typed fields together.
/// Types bundle related data without methods or inheritance (initial implementation).
///
/// # Example
///
/// ```lale
/// type Person
///     name as text
///     age as i32
/// end type
///
/// export type Point
///     x as f64
///     y as f64
/// end type
/// ```
#[derive(Debug, Clone)]
pub struct TypeDefStmt {
  /// Whether this type is exported to other modules.
  pub is_export: bool,
  /// The type name with its source location.
  pub name: Spanned<String>,
  /// The fields in this type.
  pub fields: Vec<TypeField>,
  /// Location spanning the entire type definition.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Enum definition.
///
/// An enum is a tagged union type where variants can carry typed fields.
/// Each variant maps a name to an optional set of typed fields.
///
/// # Example
///
/// ```lale
/// enum Shape
///     Circle(f64)
///     Rectangle(f64, f64)
///     Point
/// end enum
/// ```
#[derive(Debug, Clone)]
pub struct EnumDefStmt {
  /// Whether this enum is exported to other modules.
  pub is_export: bool,
  /// The enum name with its source location.
  pub name: Spanned<String>,
  /// The variants of this enum.
  pub variants: Vec<EnumVariant>,
  /// Location spanning the entire enum definition.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// A single variant in an enum definition.
///
/// Each variant has a name and optional typed fields.
/// The discriminant is the 0-based position in the variant list.
///
/// # Example
///
/// ```lale
/// Circle(f64)       // name="Circle", fields=[field0: f64]
/// Rectangle(f64, f64) // name="Rectangle", fields=[field0: f64, field1: f64]
/// Point            // name="Point", fields=[]
/// ```
#[derive(Debug, Clone)]
pub struct EnumVariant {
  /// The variant name with its source location.
  pub name: Spanned<String>,
  /// The fields of this variant (typed but unnamed; auto-named field0, field1, ...).
  pub fields: Vec<Parameter>,
  /// Location spanning this variant definition.
  pub location: SourceLocation,
}

/// A field in a type definition.
#[derive(Debug, Clone)]
pub struct TypeField {
  /// Whether this field is private (only accessible within its defining module).
  pub is_private: bool,
  /// Whether this is an `inline` field (`values as inline array of T ...`), which has no
  /// descriptor and stores its elements directly in the struct (LDP-0003 §4.2.11).
  pub is_inline: bool,
  /// The field name with its source location.
  pub name: Spanned<String>,
  /// The type of this field.
  pub field_type: TypeName,
  /// Optional physical unit for this field.
  pub unit: Option<Unit>,
  /// Location spanning this field definition.
  pub location: SourceLocation,
  /// Comments attached to this field.
  pub comments: AttachedComments,
}

/// Variable definition (with initialization).
///
/// Represents a `var` statement that declares and initializes a variable.
///
/// # Example
///
/// ```lale
/// var x as u32 = 42
/// var velocity as f64 in <m/s> = 9.8
/// export var PI as f64 = 3.14159
/// ```
#[derive(Debug, Clone)]
pub struct VarDefStmt {
  /// Whether this definition is exported to other modules.
  pub is_export: bool,
  /// Whether this definition is imported from another module.
  pub is_import: bool,
  /// True when this is a synthetic loop-variable definition. Such a variable
  /// is function-local even at the top level (it lives in the synthetic main),
  /// not a global.
  pub is_loop_var: bool,
  /// The variable name with its source location.
  pub name: Spanned<String>,
  /// Optional type annotation (inferred if not present).
  pub type_annotation: Option<TypeName>,
  /// Optional physical unit for dimensional analysis.
  pub unit: Option<Unit>,
  /// The initialization expression, or `None` for a declaration whose whole
  /// value is its stated shape: a zero-product array with constant extents
  /// (`var m as 2D array of i32 of 0 by 5 elements`, LDP-0003 §2.1.11). Every
  /// other declaration needs one (complete initialisation, §2.1.2).
  pub value: Option<Expr>,
  /// Location spanning the entire definition statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Unsafe variable declaration (no initialization).
///
/// This is explicitly marked unsafe because uninitialized variables are dangerous.
/// The programmer must explicitly acknowledge the risk.
///
/// # Example
///
/// ```lale
/// unsafe decl buffer as array of u8
/// ```
#[derive(Debug, Clone)]
pub struct UnsafeDeclStmt {
  /// Whether this declaration is exported to other modules.
  pub is_export: bool,
  /// Whether this declaration is imported from another module.
  pub is_import: bool,
  /// The variable name with its source location.
  pub name: Spanned<String>,
  /// Optional type annotation.
  pub type_annotation: Option<TypeName>,
  /// Optional physical unit for dimensional analysis.
  pub unit: Option<Unit>,
  /// Location spanning the entire declaration statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// `grow` statement: append elements to an owning array (LDP-0003 §2.1.8).
///
/// # Example
///
/// ```lale
/// grow xs by 2 = [7, 8]
/// grow dimension 2 of m by 1 = [9, 9]
/// ```
#[derive(Debug, Clone)]
pub struct GrowStmt {
  /// The resize target path (e.g. `["bag", "items"]` for `bag.items`).
  pub target: Spanned<Vec<String>>,
  /// Array indices on the target (e.g. `rows[1]`).
  pub indices: Vec<Expr>,
  /// `Some(d)` for `grow dimension d of …`; `None` for a rank-1 grow.
  /// The builder keeps the source value; semantic analysis checks `1..=rank`.
  pub dimension: Option<i64>,
  /// The amount, typed `u64 in <elements>` by semantic analysis. In the value
  /// form (`grow xs by [7, 8]`) this is the value expression itself and
  /// `amount_from_value` is set.
  pub amount: Expr,
  /// True when the amount is derived from `value`'s element count — the value
  /// form `grow xs by <array>`, which has no separate count (LDP-0003 §2.1.8).
  pub amount_from_value: bool,
  /// The initialiser for exactly the added elements; `nothing` skips the grow.
  pub value: Expr,
  /// Location spanning the entire statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// `shrink` statement: drop the last elements of an owning array.
///
/// # Example
///
/// ```lale
/// shrink xs by 3
/// shrink dimension 2 of m by 2
/// ```
#[derive(Debug, Clone)]
pub struct ShrinkStmt {
  /// The resize target path.
  pub target: Spanned<Vec<String>>,
  /// Array indices on the target.
  pub indices: Vec<Expr>,
  /// `Some(d)` for `shrink dimension d of …`; `None` for a rank-1 shrink.
  pub dimension: Option<i64>,
  /// The amount, typed `u64 in <elements>` by semantic analysis.
  pub amount: Expr,
  /// Location spanning the entire statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Assignment to an existing variable.
///
/// # Example
///
/// ```lale
/// x = 42
/// obj.field = "hello"
/// arr[0] = 1
/// ```
#[derive(Debug, Clone)]
pub struct AssignStmt {
  /// The assignment target path (e.g., ["obj", "field"] for obj.field).
  /// The span covers the first identifier in the path.
  pub target: Spanned<Vec<String>>,
  /// Array indices for indexed assignment (e.g., arr[i][j]).
  pub indices: Vec<Expr>,
  /// The value being assigned.
  pub value: Expr,
  /// Location spanning the entire assignment statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Lexicon insertion or overwrite: `key in lex = value` (LDP-0005 §2.2).
///
/// The receiver is a full expression so compound receivers
/// (`key in arr[i] = value`) and `ref` parameters are represented the same way.
#[derive(Debug, Clone)]
pub struct LexiconAssignStmt {
  /// The key expression (evaluated after the receiver).
  pub key: Expr,
  /// The mutable lexicon receiver (evaluated first).
  pub container: Expr,
  /// The value to insert or assign.
  pub value: Expr,
  /// Location spanning the entire statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Lexicon entry removal: `remove key from lex` (LDP-0005 §2.2).
#[derive(Debug, Clone)]
pub struct LexiconRemoveStmt {
  /// The key expression (evaluated after the receiver).
  pub key: Expr,
  /// The mutable lexicon receiver (evaluated first).
  pub container: Expr,
  /// Location spanning the entire statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Compound assignment operators.
#[derive(Debug, Clone, PartialEq)]
pub enum CompoundOp {
  /// Addition assignment: `+=`
  AddAssign,
  /// Subtraction assignment: `-=`
  SubAssign,
  /// Multiplication assignment: `*=`
  MulAssign,
  /// Division assignment: `/=`
  DivAssign,
  /// Modulo assignment: `%=`
  ModAssign,
}

/// Compound assignment to an existing variable.
///
/// # Example
///
/// ```lale
/// x += 5
/// counter -= 1
/// ```
#[derive(Debug, Clone)]
pub struct CompoundAssignStmt {
  /// The assignment target path with its source location.
  pub target: Spanned<Vec<String>>,
  /// Array indices for indexed assignment.
  pub indices: Vec<Expr>,
  /// The compound operator with its source location.
  pub operator: Spanned<CompoundOp>,
  /// The value being combined.
  pub value: Expr,
  /// Location spanning the entire compound assignment statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Assignment through a reference or a raw pointer.
///
/// `value at r = v` writes through the reference `r` (LDP-0012 §3.3.5);
/// `unsafe value at p = v` writes to the memory location `p` points to.
///
/// # Example
///
/// ```lale
/// var p as pointer = pointer to x
/// unsafe value at p = 42
/// unsafe value at (buf + 1 as u64) = (0 as i8)
/// ```
#[derive(Debug, Clone)]
pub struct ValueAtAssignStmt {
  /// The target expression: a reference for the safe form, or a raw pointer for
  /// the `unsafe` form (can be complex like ptr + offset).
  pub pointer: Expr,
  /// The value being written.
  pub value: Expr,
  /// True when written as `unsafe value at … = …` over a raw pointer; false for
  /// the safe `value at r = …` reference write (LDP-0012 §3.3.5).
  pub is_unsafe: bool,
  /// Location spanning the entire statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Function definition.
///
/// # Example
///
/// ```lale
/// fn add(a as i32, b as i32) returns i32
///     return a + b
/// end fn
/// ```
#[derive(Debug, Clone)]
pub struct FnDefStmt {
  /// Whether this function is exported to other modules.
  pub is_export: bool,
  /// Whether the `C` modifier follows `export` (`export C fn`): the function is
  /// exported with the **C ABI** under its plain name, for a C caller
  /// (LDP-0003 §3.3). Implies `is_export`.
  pub is_c_abi: bool,
  /// The function name with its source location.
  pub name: Spanned<String>,
  /// Function parameters.
  pub parameters: Vec<Parameter>,
  /// Return type specification.
  pub return_type: ReturnType,
  /// Optional physical unit for the return value.
  pub return_unit: Option<Unit>,
  /// Function body statements.
  pub body: Vec<Stmt>,
  /// Location spanning the entire function definition.
  pub location: SourceLocation,
  /// Symbol table for this function's scope. Populated during semantic analysis.
  /// Uses RefCell to allow mutation during analysis while AST is borrowed immutably.
  pub symbol_table: RefCell<Option<SymbolTable>>,
  /// Comments attached to this function.
  pub comments: AttachedComments,
}

/// Function signature (declaration without body).
///
/// Used for forward declarations and external C function declarations.
/// Function signatures cannot be exported; to export a function, use `fn var` with a body.
///
/// # Example
///
/// ```lale
/// fn signature add(x as i32, y as i32) returns i32
/// import fn signature sqrt(x as f64) returns f64
/// ```
#[derive(Debug, Clone)]
pub struct FnSignatureStmt {
  /// Whether this signature is imported from external linkage (C library, etc).
  /// Imported signatures are resolved at link time by the linker.
  pub is_import: bool,
  /// The function name with its source location.
  pub name: Spanned<String>,
  /// Function parameters.
  pub parameters: Vec<Parameter>,
  /// Return type specification.
  pub return_type: ReturnType,
  /// `returns copy T` (LDP-0003 §4.2.11): the foreign side keeps the buffer, so
  /// Lale makes and owns a deep copy. `ref` / `readonly ref` are part of the
  /// type itself (`TypeOwnership`), so only `copy` needs a separate marker.
  pub is_copy_return: bool,
  /// The extent clause stated after the whole return type (`of n bytes`,
  /// `of n chars`; LDP-0003 §3.3.2). Empty when the return type carries its own
  /// extents (an array) or states none.
  pub return_extents: Vec<Expr>,
  /// The noun of that clause: `elements`, `bytes`, or `chars`.
  pub return_extent_word: Option<String>,
  /// Optional physical unit for the return value.
  pub return_unit: Option<Unit>,
  /// Location spanning the entire function signature.
  pub location: SourceLocation,
  /// Comments attached to this signature.
  pub comments: AttachedComments,
}

/// Function call (both statement and expression forms).
#[derive(Debug, Clone)]
pub struct FnCall {
  /// Target function path (e.g., ["module", "func"] for module.func).
  /// Single-element for simple function calls.
  pub target: Spanned<Vec<String>>,
  /// Function call arguments.
  pub arguments: Vec<Expr>,
  /// Optional unit annotation (e.g., `sample(1, 2)<m>`).
  pub unit: Option<Unit>,
  /// Location spanning the entire function call.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
  /// Inline comments (for pretty printing).
  pub inline_comments: Vec<AttachedComment>,
}

/// Indirect call through a typed function pointer: `call cb(args)` (T-023).
#[derive(Debug, Clone)]
pub struct IndirectCall {
  /// The expression yielding the function pointer (`cb`, `obj.field`, `(expr)`).
  pub target: Box<Expr>,
  /// Call arguments.
  pub arguments: Vec<Expr>,
  /// Optional unit annotation (`call cb(x)<m>`).
  pub unit: Option<Unit>,
  /// Location spanning the entire indirect call.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
  /// Inline comments (for pretty printing).
  pub inline_comments: Vec<AttachedComment>,
}

/// If statement.
///
/// # Example
///
/// ```lale
/// if x > 0
///     write "positive"
/// else if x < 0
///     write "negative"
/// else
///     write "zero"
/// end if
/// ```
#[derive(Debug, Clone)]
pub struct IfStmt {
  /// The condition to evaluate.
  pub condition: Condition,
  /// Statements in the `then` branch.
  pub then_branch: Vec<Stmt>,
  /// Conditions and statements in `else if` branches.
  pub else_if_branches: Vec<(Condition, Vec<Stmt>)>,
  /// Statements in the `else` branch (if present).
  pub else_branch: Option<Vec<Stmt>>,
  /// Location spanning the entire if statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// When statement: a one-sided action or guard.
///
/// Unlike `if`, `when` has no `else` branch — there is no "No" side.
/// The `else_branch` field exists only so the parser can accept a mistaken
/// `else` and the semantic analyzer can produce a helpful error message.
///
/// # Example
///
/// ```lale
/// when battery_level < 10
///     write "Warning: Please plug in your charger!"
/// end when
/// ```
#[derive(Debug, Clone)]
pub struct WhenStmt {
  /// The condition to evaluate.
  pub condition: Condition,
  /// Statements in the body.
  pub body: Vec<Stmt>,
  /// Erroneous else branch — rejected by the semantic analyzer with a helpful message.
  pub else_branch: Option<Vec<Stmt>>,
  /// Location spanning the entire when statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Move on: intentional no-op placeholder.
///
/// Signals that a code path was considered and deliberately left empty.
#[derive(Debug, Clone)]
pub struct MoveOnStmt {
  /// Location in source code.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Missing code: deferred implementation placeholder.
///
/// Signals that a code path is acknowledged but not yet implemented.
/// In debug mode this emits a runtime warning; in release mode the
/// compiler rejects it as an error.
#[derive(Debug, Clone)]
pub struct MissingCodeStmt {
  /// Location in source code.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Switch statement: exhaustive pattern matching over enums.
///
/// # Example
///
/// ```lale
/// switch s
///     case Circle(r):
///         write "radius: {r}"
///     case Rectangle(w, h):
///         write "{w} x {h}"
///     default:
///         write "unknown shape"
/// end switch
/// ```
#[derive(Debug, Clone)]
pub struct SwitchStmt {
  /// The expression to match against (must evaluate to an enum type).
  pub value: Expr,
  /// The cases of the switch (one per variant).
  pub cases: Vec<SwitchCase>,
  /// Optional default case for catching unmatched cases.
  pub default_case: Option<Vec<Stmt>>,
  /// Location of the `default` keyword (if present).
  pub default_location: Option<SourceLocation>,
  /// Location spanning the entire switch statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// A single case in a switch statement.
///
/// Each case matches a specific variant and binds its fields.
#[derive(Debug, Clone)]
pub struct SwitchCase {
  /// The pattern to match against (variant name + field bindings).
  pub pattern: SwitchPattern,
  /// The body of this case.
  pub body: Vec<Stmt>,
  /// Location spanning this case.
  pub location: SourceLocation,
}

/// A pattern in a switch case: either an enum variant or a literal value.
///
/// # Example
///
/// ```lale
/// Circle(r)       // Enum { variant_name: "Circle", fields: [Bind("r")] }
/// Point           // Enum { variant_name: "Point", fields: [] }
/// Rectangle(_, _) // Enum { variant_name: "Rectangle", fields: [Discard, Discard] }
/// 200             // Literal { value: IntLiteral(200) }
/// "Saturday"      // Literal { value: StringLiteral("Saturday") }
/// ```
#[derive(Debug, Clone)]
pub enum SwitchPattern {
  /// An enum variant pattern: `Circle(r)`, `Point`, `Rectangle(_, _)`.
  Enum {
    /// The variant name being matched.
    variant_name: Spanned<String>,
    /// Field bindings/discards for the variant's fields.
    fields: Vec<SwitchPatternField>,
    /// Location spanning this pattern.
    location: SourceLocation,
  },
  /// A literal value pattern: `200`, `"Saturday"`, `true`, `'x'`.
  Literal {
    /// The literal value being matched.
    value: Box<Expr>,
    /// Location spanning this pattern.
    location: SourceLocation,
  },
}

impl SwitchPattern {
  /// The source location of this pattern.
  pub fn location(&self) -> &SourceLocation {
    match self {
      SwitchPattern::Enum { location, .. } | SwitchPattern::Literal { location, .. } => location,
    }
  }
}

/// A field in a switch pattern — either a binding or a discard.
#[derive(Debug, Clone)]
pub enum SwitchPatternField {
  /// Bind this field to a local variable: `name`
  Bind(String),
  /// Discard this field: `_`
  Discard,
}

/// Match statement: conditional branching with multiple arms.
///
/// # Example
///
/// ```lale
/// match
///     case x > 0:
///         write "positive"
///     case x < 0:
///         write "negative"
///     default:
///         write "zero"
/// end match
/// ```
#[derive(Debug, Clone)]
pub struct MatchStmt {
  /// The arms of the match (each with a guard condition).
  pub arms: Vec<MatchArm>,
  /// Optional else/default arm for when no guards match.
  pub else_arm: Vec<Stmt>,
  /// Location spanning the entire match statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// A single arm in a match statement.
#[derive(Debug, Clone)]
pub struct MatchArm {
  /// The guard condition for this arm.
  pub guard: Condition,
  /// The body of this arm.
  pub body: Vec<Stmt>,
  /// Location spanning this arm.
  pub location: SourceLocation,
}

/// A single test case within a test suite.
#[derive(Debug, Clone)]
pub struct TestCaseStmt {
  /// The case name (from the string literal).
  pub name: String,
  /// The body of this test case.
  pub body: Vec<Stmt>,
  /// Location spanning this case.
  pub location: SourceLocation,
  /// Comments attached to this case.
  pub comments: AttachedComments,
}

/// An element inside a `test suite` body: a test case, a suite-level `var`/`fn`
/// declaration, or a standalone comment/doc node. Keeping these in a single
/// ordered list preserves source fidelity — a comment between two cases stays
/// in position instead of being dropped.
#[derive(Debug, Clone)]
pub enum TestSuiteItem {
  Case(TestCaseStmt),
  /// A suite-level declaration (`Stmt::VarDef` or `Stmt::FnDef`), shared by
  /// every case in the suite and invisible outside it. Boxed to keep the enum
  /// small (Stmt is large).
  Declaration(Box<Stmt>),
  Comment(CommentStmt),
  Doc(DocStmt),
}

/// Test suite statement: a named group of test cases.
#[derive(Debug, Clone)]
pub struct TestSuiteStmt {
  /// The suite name (from the string literal).
  pub name: String,
  /// The ordered body: test cases interleaved with standalone comments/docs.
  pub items: Vec<TestSuiteItem>,
  /// Location spanning the entire suite.
  pub location: SourceLocation,
  /// Comments attached to this suite.
  pub comments: AttachedComments,
}

impl TestSuiteStmt {
  /// Iterate over just the test cases, skipping standalone comment/doc nodes.
  pub fn cases(&self) -> impl Iterator<Item = &TestCaseStmt> {
    self.items.iter().filter_map(|item| match item {
      TestSuiteItem::Case(case) => Some(case),
      _ => None,
    })
  }

  /// Iterate over just the suite-level `var`/`fn` declarations, skipping cases
  /// and standalone comment/doc nodes.
  pub fn declarations(&self) -> impl Iterator<Item = &Stmt> {
    self.items.iter().filter_map(|item| match item {
      TestSuiteItem::Declaration(stmt) => Some(stmt.as_ref()),
      _ => None,
    })
  }
}

/// Loop statement.
///
/// Supports optional iteration ranges and pre/post conditions.
///
/// # Example
///
/// ```lale
/// loop i as i32 from 1 to 10
///     write i
/// end loop
///
/// loop while x < 100
///     x = x * 2
/// end loop
/// ```
#[derive(Debug, Clone)]
pub struct LoopStmt {
  /// Optional iteration range (e.g., `i as i32 from 1 to 10`).
  pub range: Option<Range>,
  /// Optional lexicon traversal header (`loop over lex with key and value`).
  pub traversal: Option<LexiconTraversal>,
  /// Optional entry condition (checked once before entering the loop).
  pub pre_condition: Option<Condition>,
  /// Loop body statements.
  pub body: Vec<Stmt>,
  /// Optional post-condition (evaluated after each iteration).
  pub post_condition: Option<Condition>,
  /// Location spanning the entire loop statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Lexicon traversal header: `loop over <lexicon> with <key> and <value>`.
///
/// The variables are declared at traversal entry; the first is the key type
/// (`text` in v1.0) and the second the declared value type (LDP-0005 §2.3).
#[derive(Debug, Clone)]
pub struct LexiconTraversal {
  /// The traversed lexicon expression.
  pub container: Expr,
  /// The key loop variable (freely chosen name).
  pub key_var: Spanned<String>,
  /// The value loop variable (freely chosen name).
  pub value_var: Spanned<String>,
  /// Location spanning the traversal header.
  pub location: SourceLocation,
}

/// Return statement.
///
/// # Example
///
/// ```lale
/// return 42
/// return "done"
/// ```
#[derive(Debug, Clone)]
pub struct ReturnStmt {
  /// The value to return (if present).
  pub value: Option<Expr>,
  /// Location of the return statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Exit program statement: `exit program`
#[derive(Debug, Clone)]
pub struct ExitProgramStmt {
  /// Optional exit code.
  pub code: Option<i32>,
  /// Location of the exit program statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Exit loop statement: `exit loop`
#[derive(Debug, Clone)]
pub struct ExitLoopStmt {
  /// Location of the exit loop statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Rewind statement: `rewind`
#[derive(Debug, Clone)]
pub struct RewindStmt {
  /// Location of the rewind statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Write to stdout: `write expr`
#[derive(Debug, Clone)]
pub struct StdoutStmt {
  /// Whether this is an inline write (`write inline expr`).
  pub inline: bool,
  /// The expression to write.
  pub value: Expr,
  /// Location spanning the entire write statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Write to stderr: `warn expr`
#[derive(Debug, Clone)]
pub struct StderrStmt {
  /// The expression to write.
  pub value: Expr,
  /// Location spanning the entire warn statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Log output to stderr: `log expr`
#[derive(Debug, Clone)]
pub struct LogStmt {
  /// The expression to log.
  pub value: Expr,
  /// Location spanning the entire log statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Debug output to stderr: `debug expr` — expands to `warn "DEBUG: expr = {expr}"`
#[derive(Debug, Clone)]
pub struct DebugStmt {
  /// The expression to debug.
  pub value: Expr,
  /// Source text of the expression (for the label).
  pub expr_text: String,
  /// Location spanning the entire debug statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Read from stdin: `read var`
#[derive(Debug, Clone)]
pub struct StdinStmt {
  /// Target variable path.
  pub target: Spanned<Vec<String>>,
  /// Location spanning the entire read statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Error stack push statement: `add error expr`.
#[derive(Debug, Clone)]
pub struct AddErrorStmt {
  /// The expression whose string value is pushed onto the error stack.
  pub value: Expr,
  /// Location spanning the entire statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Alert error messages statement: `alert error messages`.
#[derive(Debug, Clone)]
pub struct AlertErrorsStmt {
  /// Location spanning the entire statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Alert output statement: `alert expr`.
/// Prints to stderr with a red "Alert" prefix.
#[derive(Debug, Clone)]
pub struct AlertStmt {
  /// The expression to output.
  pub value: Expr,
  /// Location spanning the entire statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Compile-time if statement.
#[derive(Debug, Clone)]
pub struct CtIfStmt {
  /// The compile-time condition.
  pub condition: Condition,
  /// Statements in the then branch.
  pub then_branch: Vec<Stmt>,
  /// Else-if branches.
  pub else_if_branches: Vec<(Condition, Vec<Stmt>)>,
  /// Optional else branch.
  pub else_branch: Option<Vec<Stmt>>,
  /// Location of the compile-time if.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Compile-time fail: `#fail "message"`
#[derive(Debug, Clone)]
pub struct CtFailStmt {
  /// The error message.
  pub message: String,
  /// Location of the fail statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Compile-time warn: `#warn "message"`
#[derive(Debug, Clone)]
pub struct CtWarnStmt {
  /// The warning message.
  pub message: String,
  /// Location of the warn statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Compile-time when: one-sided guard evaluated at compile time.
#[derive(Debug, Clone)]
pub struct CtWhenStmt {
  /// The compile-time condition.
  pub condition: Condition,
  /// Statements in the body.
  pub body: Vec<Stmt>,
  /// Erroneous `#else` branch — rejected by the semantic analyzer with a helpful
  /// message, mirroring `WhenStmt.else_branch`.
  pub else_branch: Option<Vec<Stmt>>,
  /// Location spanning the entire when statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Compile-time match: ordered condition chain evaluated at compile time.
#[derive(Debug, Clone)]
pub struct CtMatchStmt {
  /// The arms (each with a guard condition).
  pub arms: Vec<MatchArm>,
  /// Optional else/default arm.
  pub else_arm: Vec<Stmt>,
  /// Location spanning the entire match statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// Compile-time switch: value dispatch over literal cases at compile time.
#[derive(Debug, Clone)]
pub struct CtSwitchStmt {
  /// The expression to match against.
  pub value: Expr,
  /// The literal cases.
  pub cases: Vec<CtSwitchCase>,
  /// Optional default case.
  pub default_case: Vec<Stmt>,
  /// Location spanning the entire switch statement.
  pub location: SourceLocation,
  /// Comments attached to this statement.
  pub comments: AttachedComments,
}

/// A single compile-time switch case (`#case <literal>:`).
#[derive(Debug, Clone)]
pub struct CtSwitchCase {
  /// The literal to compare against.
  pub value: Expr,
  /// The body of this case.
  pub body: Vec<Stmt>,
  /// Location spanning this case.
  pub location: SourceLocation,
}

/// Documentation comment (captured as a statement).
#[derive(Debug, Clone)]
pub struct DocStmt {
  /// The comment content (without `///` prefix).
  pub content: String,
  /// Location of the comment.
  pub location: SourceLocation,
}

/// Regular comment (captured as a statement for structure preservation).
#[derive(Debug, Clone)]
pub struct CommentStmt {
  /// The comment content (without `//` prefix).
  pub content: String,
  /// Location of the comment.
  pub location: SourceLocation,
}

/// Comments attached to an AST node.
#[derive(Debug, Clone, Default)]
pub struct AttachedComments {
  /// Leading comments (before the node).
  pub leading: Vec<AttachedComment>,
  /// Trailing comments (after the node, on the same line), in source order.
  pub trailing: Vec<AttachedComment>,
}

/// A single attached comment (either doc or regular).
#[derive(Debug, Clone)]
pub enum AttachedComment {
  /// A documentation comment (starts with `///`).
  Doc(DocStmt),
  /// A regular comment (starts with `//`).
  Comment(CommentStmt),
}

/// Ownership wrapper on a type (LDP-0003 §4.2.11, LDP-0012 §3.3).
///
/// `Owned` is the ordinary owning type. `Ref` is `ref of T` (a non-owning reference),
/// `View` is `view of T` (a deferred ranged view), and either may be `readonly`.
/// Wrappers nest as written: `ref of view of T` stores
/// `ownership = Ref { .. }` and `nested_ownership = [View { .. }]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TypeOwnership {
  /// An ordinary owning type.
  #[default]
  Owned,
  /// `ref of T` — a non-owning reference.
  Ref {
    /// `readonly ref of T`.
    readonly: bool,
  },
  /// `view of T` — a ranged view (deferred to 2.0.0).
  View {
    /// `readonly view of T`.
    readonly: bool,
  },
}

/// Type name with optional array dimensions.
#[derive(Debug, Clone)]
/// A fully-qualified type in the Lale type system.
///
/// Represents a type annotation as written in source code, including the base
/// primitive or user-defined type, the array element and rank
/// (`2D array of i32` stores `i32` plus rank 2), and the optional marker (`T?`
/// sets `optional_depth`).
///
/// # Examples
///
/// ```text
/// i32                 -> base_type = I32, no array element, not optional
/// array of i32        -> base_type = I32, array_element = Some(<`i32`>), rank 1
/// 2D array of i32     -> base_type = I32, array_element = Some(<`array of i32`>), rank 2
/// array of array of i32 -> array_element = Some(<`array of i32`>), rank 1 (jagged)
/// f64?                -> base_type = F64, optional_depth = 1
/// text??              -> base_type = Text, optional_depth = 2
/// lexicon of text to f64 -> lexicon_key = Some(text), lexicon_value = Some(f64)
/// ```
pub struct TypeName {
  /// The base type.
  pub base_type: BaseType,
  /// For a function type `fn (params) returns ret` (T-023) — the signature.
  /// `None` for every other spelling.
  pub function_signature: Option<Box<FunctionType>>,
  /// For a dynamic array written `array of T` / `ND array of T` — the element type. `None` for
  /// every other spelling. The grammar also accepts a nested element type (`array of array of T`),
  /// which is the explicit **jagged** form (LDP-0003 §4.2.12).
  pub array_element: Option<Box<TypeName>>,
  /// For a lexicon `lexicon of <key> to <value>` — the key type. Retained in
  /// the AST so semantic analysis can name a non-`text` key in its diagnostic
  /// (LDP-0005 §2, criterion 2).
  pub lexicon_key: Option<Box<TypeName>>,
  /// For a lexicon `lexicon of <key> to <value>` — the value type.
  pub lexicon_value: Option<Box<TypeName>>,
  /// For a rectangular array `ND array of T` — the rank N (1 for `array of T`, 2 for
  /// `2D array of T`, and so on). `0` for a non-array type. The jagged form
  /// `array of array of T` is rank 1 with a nested `array_element`.
  pub rank: u64,
  /// Array dimensions (each element is a dimension size expression).
  pub array_dimensions: Vec<Expr>,
  /// Uniform-fill value carried out of an extent clause
  /// (`as array of i32 of 10 elements filled with 0`, LDP-0003 §2.1.2).
  /// The builder moves this into the declaration's initialiser and clears it;
  /// semantic analysis rejects it in every other type position.
  pub fill_value: Option<Box<Expr>>,
  /// Number of optional markers (`T?` is 1, `T??` is 2; 0 is not optional).
  /// Multi-`?` is LDP-0005 §4 amendment 1; nested optionals are consumed one
  /// layer at a time (`has value` / `value of`).
  pub optional_depth: u32,
  /// The outermost ownership wrapper: `Owned` for an ordinary type, `ref of T` /
  /// `view of T` otherwise (LDP-0003 §4.2.11).
  pub ownership: TypeOwnership,
  /// Inner ownership wrappers beyond `ownership`, from outermost to innermost.
  /// `ref of view of T` records `ownership = Ref { .. }` and
  /// `nested_ownership = [View { .. }]`; `ref of T` and owning types have an
  /// empty vector. This preserves each wrapper's kind so diagnostics can
  /// distinguish `ref of view of T` from `ref of ref of T` (LDP-0003 §3.1.4).
  pub nested_ownership: Vec<TypeOwnership>,
  /// Location of the type name.
  pub location: SourceLocation,
}

impl TypeName {
  /// True for a function pointer type (`fn (params) returns ret`).
  pub fn is_function(&self) -> bool {
    self.function_signature.is_some()
  }

  /// Returns true if this is a pointer type.
  pub fn is_pointer(&self) -> bool {
    matches!(self.base_type, BaseType::Pointer)
  }

  /// True when this type is a dynamic array — `array of T`, `ND array of T`, or the
  /// nested jagged form `array of array of T` (LDP-0003 §4.2.12).
  pub fn is_array(&self) -> bool {
    self.array_element.is_some()
  }

  /// True when this type is a lexicon — `lexicon of T to U`.
  pub fn is_lexicon(&self) -> bool {
    self.lexicon_value.is_some()
  }

  /// Whether this type carries at least one optional marker (`T?`).
  pub fn is_optional(&self) -> bool {
    self.optional_depth > 0
  }

  /// True for a non-owning reference type (`ref of T` / `view of T`).
  pub fn is_reference(&self) -> bool {
    !matches!(self.ownership, TypeOwnership::Owned)
  }

  /// All ownership wrappers from outermost to innermost. Empty for owning types.
  /// `ref of view of T` yields `[Ref { .. }, View { .. }]`.
  pub fn ownership_chain(&self) -> Vec<TypeOwnership> {
    if matches!(self.ownership, TypeOwnership::Owned) {
      return Vec::new();
    }
    let mut chain = Vec::with_capacity(1 + self.nested_ownership.len());
    chain.push(self.ownership);
    chain.extend(self.nested_ownership.iter().copied());
    chain
  }

  /// True when an ownership wrapper is applied to another wrapper
  /// (`ref of ref of T`, `ref of view of T`, …).
  pub fn has_nested_ownership(&self) -> bool {
    !self.nested_ownership.is_empty()
  }

  /// Wrap this type with `wrapper` as the new outermost ownership wrapper,
  /// preserving any existing wrapper chain. `Owned` is a no-op.
  pub fn wrap_ownership(&mut self, wrapper: TypeOwnership) {
    if matches!(wrapper, TypeOwnership::Owned) {
      return;
    }
    let mut chain = self.ownership_chain();
    chain.insert(0, wrapper);
    self.ownership = chain[0];
    self.nested_ownership = chain[1..].to_vec();
  }

  /// True for the **jagged** form, where the element type is itself an array
  /// (`array of array of T`, and any rank-prefixed array whose element is an array).
  /// Ragged rows are permitted for this form.
  pub fn is_jagged(&self) -> bool {
    self
      .array_element
      .as_ref()
      .is_some_and(|element| element.array_element.is_some())
  }

  /// True for a **rectangular** array: an array whose element is a scalar, so the whole
  /// value is one contiguous block (`array of T` and `ND array of T`). Rectangular arrays
  /// require equal row lengths; the jagged form does not (LDP-0003 §4.2.12).
  pub fn is_rectangular(&self) -> bool {
    self.array_element.is_some() && !self.is_jagged()
  }
}

/// Base types in Lale.
#[derive(Debug, Clone, PartialEq)]
pub enum BaseType {
  U8,
  I8,
  U16,
  I16,
  U32,
  I32,
  U64,
  I64,
  F16,
  F32,
  F64,
  Text,
  Bool,
  Byte,
  Char,
  /// Raw pointer type.
  /// Pointer type.
  Pointer,
  /// Typed code pointer: `fn (params) returns ret` (T-023). The parameter and
  /// return types live in `TypeName::function_signature`.
  Function,
  /// User-defined type name.
  Custom(String),
}

/// A function type parameter: a type with an optional physical unit.
#[derive(Debug, Clone)]
pub struct FunctionTypeParameter {
  /// Parameter type.
  pub type_name: TypeName,
  /// Optional physical unit (`f64 in <m>`).
  pub unit: Option<Unit>,
  /// Location of the parameter type.
  pub location: SourceLocation,
}

/// The signature of a function pointer type `fn (params) returns ret in <u>` (T-023).
#[derive(Debug, Clone)]
pub struct FunctionType {
  /// Parameter types and units.
  pub parameters: Vec<FunctionTypeParameter>,
  /// Return type (`returns nothing` or `returns T`).
  pub return_type: ReturnType,
  /// Optional unit of the return value (`returns f64 in <s>`).
  pub return_unit: Option<Unit>,
  /// Location of the signature.
  pub location: SourceLocation,
}

/// Physical unit annotation.
#[derive(Debug, Clone)]
pub struct Unit {
  /// The raw unit string as written in source (e.g., "kg*m^2/s^2").
  pub raw: String,
  /// Location of the unit annotation.
  pub location: SourceLocation,
}

/// Whether a function parameter carries the explicit `copy` annotation.
///
/// Every parameter is passed by value (LDP-0012 §3.1). There is no `ref` pass
/// mode; a parameter that needs non-owning access declares a `ref of T` type and
/// the caller writes `ref to x`. `copy` is only a definition-site annotation
/// that acknowledges the by-value copy and silences the aggregate-copy warning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ParameterPassMode {
  /// No modifier — copied by value (warns for aggregate types).
  #[default]
  ByValue,
  /// `copy` keyword — explicit by-value acknowledgement (silences the aggregate warning).
  ByValueExplicit,
}

impl ParameterPassMode {
  /// True when `copy` was written explicitly (by-value, no warning).
  pub fn is_explicit_copy(&self) -> bool {
    matches!(self, Self::ByValueExplicit)
  }

  /// Serialize to the stable string form persisted in the symbol database.
  pub fn to_str(&self) -> &'static str {
    match self {
      Self::ByValue => "copy",
      Self::ByValueExplicit => "copy_explicit",
    }
  }

  /// Reconstruct from the stable string form persisted in the symbol database.
  ///
  /// Legacy rows carrying `pass_mode = 'ref'` are mapped to `ByValue`: the `ref`
  /// parameter pass mode was removed (LDP-0012 §3.6) and a database row must not
  /// resurrect it.
  pub fn from_db_str(s: &str) -> Self {
    match s {
      "copy_explicit" => Self::ByValueExplicit,
      "ref" => Self::ByValue,
      _ => Self::ByValue,
    }
  }
}

/// Function parameter.
#[derive(Debug, Clone)]
pub struct Parameter {
  /// Whether the parameter has an explicit `copy` annotation (every parameter
  /// is passed by value; LDP-0012 §3.1).
  pub pass_mode: ParameterPassMode,
  /// The parameter name with its source location.
  pub name: Spanned<String>,
  /// Type annotation for this parameter.
  pub type_annotation: TypeName,
  /// Optional physical unit.
  pub unit: Option<Unit>,
  /// Location spanning the entire parameter declaration.
  pub location: SourceLocation,
}

/// Return type of a function.
#[derive(Debug, Clone)]
pub struct ReturnType {
  /// The kind of return type.
  pub kind: ReturnTypeKind,
  /// Location of the return type specification.
  pub location: SourceLocation,
}

/// Return type variants.
#[derive(Debug, Clone)]
pub enum ReturnTypeKind {
  /// Function returns nothing (void).
  Nothing,
  /// Function returns a value of the specified type.
  Type(TypeName),
}

/// A condition in if/loop statements.
///
/// Supports optional negation (not).
#[derive(Debug, Clone)]
pub struct Condition {
  /// The condition expression.
  pub expr: Expr,
  /// Whether the condition is negated (not expr).
  pub negated: bool,
  /// Location of the condition.
  pub location: SourceLocation,
}

/// A range for loop iteration: `variable as Type from expr to expr [step expr]`
#[derive(Debug, Clone)]
pub struct Range {
  /// The loop variable with its source location.
  pub variable: Spanned<String>,
  /// The type of the loop variable.
  pub var_type: TypeName,
  /// Starting expression.
  pub from: Expr,
  /// Ending expression (inclusive).
  pub to: Expr,
  /// Optional step expression (default step depends on from/to).
  pub step: Option<Expr>,
  /// Location spanning the entire range.
  pub location: SourceLocation,
}

use crate::types::{NormalizedUnit, Rational};

/// Expression unit (result of unit analysis for expressions).
///
/// This represents the physical unit of an expression as computed during
/// semantic analysis. Unlike `Unit` which is a syntactic element, `ExprUnit`
/// is a semantic property derived from unit propagation rules.
///
/// Units are stored in normalized form for correct comparison of semantically
/// equivalent units like `kg*m^2/s^2` and `<kg>*<m/s>^2`.
#[derive(Debug, Clone)]
pub enum ExprUnit {
  /// No physical unit (pure number, bool, string, etc.)
  Unitless,
  /// A known physical unit in normalized form
  Unit(NormalizedUnit),
  /// Unit is unknown due to missing info or prior error
  Unknown,
}

impl PartialEq for ExprUnit {
  fn eq(&self, other: &Self) -> bool {
    match (self, other) {
      (ExprUnit::Unitless, ExprUnit::Unitless) => true,
      (ExprUnit::Unknown, ExprUnit::Unknown) => true,
      (ExprUnit::Unit(a), ExprUnit::Unit(b)) => a == b,
      _ => false,
    }
  }
}

impl Eq for ExprUnit {}

impl ExprUnit {
  /// Create an ExprUnit from an optional Unit.
  pub fn from_option(unit: &Option<Unit>) -> Self {
    match unit {
      Some(u) => ExprUnit::from_string(&u.raw),
      None => ExprUnit::Unitless,
    }
  }

  /// Create an ExprUnit from a unit string.
  pub fn from_string(s: &str) -> Self {
    let normalized = NormalizedUnit::parse(s);
    if normalized.is_unitless() {
      ExprUnit::Unitless
    } else {
      ExprUnit::Unit(normalized)
    }
  }

  /// Check if this unit is without unit.
  pub fn is_unitless(&self) -> bool {
    matches!(self, ExprUnit::Unitless)
  }

  /// Check if this unit is unknown.
  pub fn is_unknown(&self) -> bool {
    matches!(self, ExprUnit::Unknown)
  }

  /// Check if two units are compatible (same unit or one is unknown).
  pub fn same_unit(u1: &ExprUnit, u2: &ExprUnit) -> bool {
    match (u1, u2) {
      (ExprUnit::Unknown, _) | (_, ExprUnit::Unknown) => true,
      (ExprUnit::Unitless, ExprUnit::Unitless) => true,
      (ExprUnit::Unit(a), ExprUnit::Unit(b)) => a == b,
      _ => false,
    }
  }

  /// Combine two units through multiplication.
  pub fn combine_mul(u1: &ExprUnit, u2: &ExprUnit) -> ExprUnit {
    match (u1, u2) {
      (ExprUnit::Unknown, _) | (_, ExprUnit::Unknown) => ExprUnit::Unknown,
      (ExprUnit::Unitless, u) | (u, ExprUnit::Unitless) => u.clone(),
      (ExprUnit::Unit(a), ExprUnit::Unit(b)) => ExprUnit::Unit(a.multiply(b)),
    }
  }

  /// Combine two units through division.
  pub fn combine_div(u1: &ExprUnit, u2: &ExprUnit) -> ExprUnit {
    match (u1, u2) {
      (ExprUnit::Unknown, _) | (_, ExprUnit::Unknown) => ExprUnit::Unknown,
      (u, ExprUnit::Unitless) => u.clone(),
      (ExprUnit::Unitless, ExprUnit::Unit(b)) => {
        ExprUnit::Unit(NormalizedUnit::unitless().divide(b))
      }
      (ExprUnit::Unit(a), ExprUnit::Unit(b)) => ExprUnit::Unit(a.divide(b)),
    }
  }

  /// Apply an exponent to a unit.
  pub fn power(u: &ExprUnit, exp: Rational) -> ExprUnit {
    match u {
      ExprUnit::Unknown => ExprUnit::Unknown,
      ExprUnit::Unitless => ExprUnit::Unitless,
      ExprUnit::Unit(nu) => {
        let result = nu.power(exp);
        if result.is_unitless() {
          ExprUnit::Unitless
        } else {
          ExprUnit::Unit(result)
        }
      }
    }
  }

  /// Get a display string for error messages.
  pub fn display(&self) -> String {
    match self {
      ExprUnit::Unitless => "unitless".to_string(),
      ExprUnit::Unknown => "unknown".to_string(),
      ExprUnit::Unit(nu) => format!("<{}>", nu),
    }
  }
}

/// Expression types.
#[derive(Debug, Clone)]
pub enum Expr {
  /// Binary operation: `a + b`
  Binary(BinaryExpr),
  /// Unary operation: `-a`, `not a`
  Unary(UnaryExpr),
  /// Type conversion: `x as T`
  Conversion(ConversionExpr),
  /// Identifier reference
  Identifier(IdentifierExpr),
  /// Integer literal
  IntLiteral(IntLiteral),
  /// Unsigned integer literal
  UintLiteral(UintLiteral),
  /// Float literal
  FloatLiteral(FloatLiteral),
  /// Hex literal
  HexLiteral(HexLiteral),
  /// Raw-bytes literal: `0x[01 02 AF]`
  BinaryLiteral(BinaryLiteral),
  /// Character literal
  CharLiteral(CharLiteral),
  /// Boolean literal
  BoolLiteral(BoolLiteral),
  /// String literal (with embedded value support)
  StringLiteral(StringLiteral),
  /// Array literal
  ArrayLiteral(ArrayLiteral),
  /// Lexicon literal: `{ "a": 1, "b": 2 }`
  LexiconLiteral(LexiconLiteral),
  /// Key-first lexicon lookup: `key in lexicon`
  KeyIn(KeyInExpr),
  /// Membership suffix: `expr exists` (meaningful on a key-in lookup)
  Exists(Box<Expr>),
  /// Function call as expression
  FnCallExpr(FnCall),
  /// Indirect call through a function pointer: `call cb(args)`
  IndirectCall(IndirectCall),
  /// Member access: `obj.field`
  MemberAccess(MemberAccess),
  /// Array indexing: `arr[i]`
  ArrayIndex(ArrayIndex),
  /// Compiler constant: `#main`, `#source_file`, etc.
  CompilerConst(CompilerConst),
  /// Grouped expression (parenthesized)
  Grouped(Box<Expr>),
  /// Optional presence check: `expr has value`
  HasValue(Box<Expr>),
  /// Optional absence check: `expr has no value`
  HasNoValue(Box<Expr>),
  /// Nothing literal: `nothing`
  NothingExpr,
  /// Error stack check: `errors has messages`
  HasErrors,
  /// Pop last error: `last error`
  LastError,
  /// Optional propagation: `expr?` — returns nothing if absent
  TryPropagate(Box<Expr>),
  /// Heap allocation: `allocate(size)` — returns a pointer
  Allocate(AllocateExpr),
}

/// Allocate expression: `allocate(size_expr)`
#[derive(Debug, Clone)]
pub struct AllocateExpr {
  /// The size expression (must evaluate to u64)
  pub size: Box<Expr>,
  /// Location spanning the entire expression
  pub location: SourceLocation,
}

/// Binary expression.
#[derive(Debug, Clone)]
pub struct BinaryExpr {
  /// Left operand.
  pub left: Box<Expr>,
  /// The binary operator.
  pub operator: BinaryOp,
  /// Right operand.
  pub right: Box<Expr>,
  /// Location of the operator (for precise error reporting).
  pub location: SourceLocation,
}

/// Binary operators.
#[derive(Debug, Clone, PartialEq, Copy)]
pub enum BinaryOp {
  // Logical
  Or,
  And,
  Xor,
  // Bit operations
  BitAnd,
  BitOr,
  BitXor,
  // Comparison
  Eq,
  NotEq,
  Lt,
  Gt,
  LtEq,
  GtEq,
  // Arithmetic
  Add,
  Sub,
  Mul,
  Div,
  /// Element-wise (Hadamard) array division: `a ⊘ b` (LDP-0003 §3.7).
  /// Scalars use `/`; `⊘` is defined only between two arrays of equal shape.
  HadamardDiv,
  Mod,
  Pow,
  // Bitwise shifts
  UnsignedLeftShift,
  UnsignedRightShift,
  SignedLeftShift,
  SignedRightShift,
  // Other
  Append,
  // Vector operations
  Dot,
  Cross,
}

/// Unary expression.
#[derive(Debug, Clone)]
pub struct UnaryExpr {
  /// The unary operator.
  pub operator: UnaryOp,
  /// The operand.
  pub operand: Box<Expr>,
  /// Location of the operator.
  pub location: SourceLocation,
}

/// Unary operators.
#[derive(Debug, Clone, PartialEq)]
pub enum UnaryOp {
  /// Negation: `-x`
  Neg,
  /// Logical not: `not x`
  Not,
  /// Bitwise invert: `invert x`
  Invert,
  /// Type query: `type of x`
  TypeOf,
  /// Size query: `size of x`
  SizeOf,
  /// Unit query: `unit of x`
  UnitOf,
  /// Pointer creation: `pointer to x`
  PointerTo,
  /// Reference creation: `ref to x` (LDP-0003 §3.1.4)
  RefTo,
  /// Owning copy: `copy of x` (LDP-0003 §3.1.4)
  CopyOf,
  /// Safe reference read: `value at r` (LDP-0012 §3.3.5, LDP-0013 §3.1.4).
  ValueAt,
  /// Raw-pointer dereference: `unsafe value at p`.
  UnsafeValueAt,
  /// Unsafe bit reinterpretation: `unsafe bitcast value at x`
  UnsafeBitcast,
  /// Optional extraction: `value of x`
  ValueOf,
}

/// Type conversion expression: `x as T`, optionally carrying a format clause.
///
/// `x as text format width 6` keeps the clause on the explicit conversion.
/// `x format width 6` in an allowed position creates an implicit conversion to
/// `text` with `implicit_text = true` (LDP-0014).
#[derive(Debug, Clone)]
pub struct ConversionExpr {
  /// The expression to convert.
  pub operand: Box<Expr>,
  /// The target type.
  pub target_type: TypeName,
  /// Location of the `as` keyword (or the format clause for an implied
  /// conversion).
  pub location: SourceLocation,
  /// Format clause attached to this conversion, if any.
  pub format: Option<FormatClause>,
  /// True when the conversion was introduced by a format clause without an
  /// explicit `as text`.
  pub implicit_text: bool,
}

/// One format clause: `format modifier, modifier, ...` (LDP-0014).
#[derive(Debug, Clone)]
pub struct FormatClause {
  /// The modifiers in source order. Operands are evaluated left to right.
  pub modifiers: Vec<FormatModifier>,
  /// Location of the `format` keyword.
  pub location: SourceLocation,
}

/// One modifier of a format clause.
#[derive(Debug, Clone)]
pub struct FormatModifier {
  /// The modifier and its bounded operand (if any).
  pub kind: FormatModifierKind,
  /// Location of the modifier.
  pub location: SourceLocation,
}

/// Modifier kinds accepted by the format clause grammar.
#[derive(Debug, Clone)]
pub enum FormatModifierKind {
  Width(Box<Expr>),
  Places(Box<Expr>),
  Significant(Box<Expr>),
  Limit(Box<Expr>),
  Group(Box<Expr>),
  Summary,
  Padding(PaddingMode),
  Sign(SignMode),
  Alignment(AlignmentMode),
  Kind(FormatKind),
}

/// Fill character for the `padding` modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaddingMode {
  Zeros,
  Spaces,
}

/// Sign placement for the `sign` modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignMode {
  Plus,
  Space,
}

/// Alignment for width padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignmentMode {
  Left,
  Right,
  Center,
}

/// Representation kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatKind {
  Decimal,
  Hexadecimal,
  Octal,
  Binary,
  Scientific,
}

/// Identifier expression - can be a bare name (`sqrt`) or a path name using `.` (`math.sqrt`).
#[derive(Debug, Clone)]
pub struct IdentifierExpr {
  /// The identifier path (e.g., ["math", "sin"] for "math.sin").
  pub path: Vec<String>,
  /// Location of the identifier.
  pub location: SourceLocation,
}

/// The name of the one constant built into the language itself: `π`.
pub const PI_CONSTANT_NAME: &str = "π";

/// The value of the built-in constant `π`, as the nearest `f64`.
pub const PI_CONSTANT_VALUE: f64 = std::f64::consts::PI;

impl IdentifierExpr {
  /// Get the bare name (last part of the path). For `math.sqrt`, returns `"sqrt"`.
  pub fn name(&self) -> &str {
    self.path.last().map(|s| s.as_str()).unwrap_or("")
  }

  /// Get the full qualified name as "module.module.name".
  pub fn full_path(&self) -> String {
    self.path.join(".")
  }

  /// Returns true if this identifier uses a path (contains `.`), e.g. `math.sqrt`.
  /// Returns false for bare names like `sqrt` with no path separator.
  pub fn is_qualified(&self) -> bool {
    self.path.len() > 1
  }

  /// Returns true if this identifier is the reserved constant `π`.
  pub fn is_pi(&self) -> bool {
    self.path.len() == 1 && self.path[0] == PI_CONSTANT_NAME
  }
}

/// Integer literal.
#[derive(Debug, Clone)]
pub struct IntLiteral {
  /// The integer value.
  pub value: i64,
  /// Optional physical unit.
  pub unit: Option<Unit>,
  /// Location of the literal.
  pub location: SourceLocation,
}

/// Unsigned integer literal.
#[derive(Debug, Clone)]
pub struct UintLiteral {
  /// The unsigned integer value.
  pub value: u64,
  /// Optional physical unit.
  pub unit: Option<Unit>,
  /// Location of the literal.
  pub location: SourceLocation,
}

/// Float literal.
#[derive(Debug, Clone)]
pub struct FloatLiteral {
  /// The floating-point value.
  pub value: f64,
  /// Optional physical unit.
  pub unit: Option<Unit>,
  /// Location of the literal.
  pub location: SourceLocation,
}

/// Hex literal.
#[derive(Debug, Clone)]
pub struct HexLiteral {
  /// The hex string (including 0x prefix).
  pub value: String,
  /// Location of the literal.
  pub location: SourceLocation,
}

/// Raw-bytes literal (`0x[01 02 AF]`).
#[derive(Debug, Clone)]
pub struct BinaryLiteral {
  /// The literal's bytes, in written order.
  pub bytes: Vec<u8>,
  /// Location of the literal.
  pub location: SourceLocation,
}

/// Character literal.
#[derive(Debug, Clone)]
pub struct CharLiteral {
  /// The character value.
  pub value: char,
  /// Location of the literal.
  pub location: SourceLocation,
}

/// Boolean literal.
#[derive(Debug, Clone)]
pub struct BoolLiteral {
  /// The boolean value.
  pub value: bool,
  /// Location of the literal.
  pub location: SourceLocation,
}

/// String literal with embedding support.
#[derive(Debug, Clone)]
pub struct StringLiteral {
  /// The parts of the string (text and embedded values).
  pub parts: Vec<StringPart>,
  /// Location of the entire string literal.
  pub location: SourceLocation,
}

/// Part of a string (text or embedding).
#[derive(Debug, Clone)]
pub enum StringPart {
  /// A text segment with its source location.
  Text(Spanned<String>),
  /// An embedded expression: `{expr}`.
  EmbeddedValue(Box<Expr>),
}

/// Array literal.
#[derive(Debug, Clone)]
pub struct ArrayLiteral {
  /// The array elements.
  pub elements: Vec<Expr>,
  /// If Some, this is a fill literal. The element value, used by both the legacy
  /// `[fill with v]` form and the new `[fill N elements with v]` form.
  pub fill: Option<Box<Expr>>,
  /// Explicit element count for the rank-1 uniform fill (`of N elements filled with v`).
  /// `None` when `fill_dims` is used (rank N) or when this is not a fill.
  pub fill_count: Option<Box<Expr>>,
  /// Per-dimension extents for a **rank-N** uniform fill
  /// (`of 3 by 4 elements filled with v`). Empty for every other literal,
  /// including a rank-1 fill, whose single extent is `fill_count`.
  pub fill_dims: Vec<Expr>,
  /// Location of the array literal.
  pub location: SourceLocation,
}

/// Lexicon literal: `{ key: value, ... }` (LDP-0005 §2).
///
/// An empty literal `{}` is typed contextually from its declaration or
/// assignment target. Entries evaluate in source order, key then value.
#[derive(Debug, Clone)]
pub struct LexiconLiteral {
  /// The entries in source order.
  pub entries: Vec<LexiconEntry>,
  /// Location of the literal.
  pub location: SourceLocation,
}

/// One `key: value` entry of a lexicon literal.
#[derive(Debug, Clone)]
pub struct LexiconEntry {
  /// The key expression.
  pub key: Expr,
  /// The value expression.
  pub value: Expr,
  /// Location spanning the entry.
  pub location: SourceLocation,
}

/// Key-first lexicon lookup expression: `key in lexicon` (LDP-0005 §2.2).
///
/// The receiver is evaluated first and is captured for the operation's
/// duration; the key expression is evaluated second, exactly once each.
#[derive(Debug, Clone)]
pub struct KeyInExpr {
  /// The key expression.
  pub key: Box<Expr>,
  /// The lexicon receiver expression.
  pub container: Box<Expr>,
  /// Location of the whole key-in expression.
  pub location: SourceLocation,
}

/// Member access expression.
#[derive(Debug, Clone)]
pub struct MemberAccess {
  /// The object being accessed.
  pub object: Box<Expr>,
  /// The member name with its source location.
  pub member: Spanned<String>,
  /// Location of the entire member access.
  pub location: SourceLocation,
}

/// Array index expression.
#[derive(Debug, Clone)]
pub struct ArrayIndex {
  /// The array being indexed.
  pub array: Box<Expr>,
  /// The index expressions.
  pub indices: Vec<Expr>,
  /// Location of the entire indexing expression.
  pub location: SourceLocation,
}

/// Compiler constants.
#[derive(Debug, Clone)]
pub struct AssertStmt {
  pub condition: Expr,
  pub location: SourceLocation,
  pub comments: AttachedComments,
}

#[derive(Debug, Clone)]
pub struct CompilerConst {
  /// The kind of compiler constant.
  pub kind: CompilerConstKind,
  /// Location of the compiler constant.
  pub location: SourceLocation,
}

/// Compiler constant variants.
#[derive(Debug, Clone, PartialEq)]
pub enum CompilerConstKind {
  /// `#main` - true if this is the main module
  Main,
  /// `#source_file` - the source file name
  SourceFile,
  /// `#source_line` - the current line number
  SourceLine,
  /// `#compile_time` - the compilation timestamp
  CompileTime,
  /// `#compiler_version` - the compiler version
  CompilerVersion,
  /// `__function__` - the current function name
  Function,
  /// `#posix` - true when the target provides a POSIX-shaped C library
  Posix,
  /// `#linux` - true for Linux and Android
  Linux,
  /// `#darwin` - true for Apple targets (macOS, iOS, tvOS, watchOS)
  Darwin,
  /// `#wasi` - true for the WebAssembly System Interface
  Wasi,
  /// `#windows` - true if running on Windows
  Windows,
  /// `#debug` - true in debug mode (default), false with --release
  Debug,
  /// `#mode` - the execution mode as a string: "run" or "test"
  Mode,
}

// ==================== UNIT TESTS ====================

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn test_spanned_new() {
    let loc = SourceLocation {
      line: 1,
      col: 5,
      start_pos: 4,
      end_pos: 10,
      source_file: "test.lale".to_string(),
    };
    let spanned = Spanned::new("hello".to_string(), loc.clone());

    assert_eq!(spanned.node, "hello");
    assert_eq!(spanned.span.line, 1);
    assert_eq!(spanned.span.col, 5);
    assert_eq!(spanned.span.start_pos, 4);
    assert_eq!(spanned.span.end_pos, 10);
  }

  #[test]
  fn test_spanned_value_and_location() {
    let loc = SourceLocation::dummy();
    let spanned = Spanned::new(42, loc);

    assert_eq!(*spanned.value(), 42);
    assert_eq!(spanned.location().line, 0);
  }

  #[test]
  fn test_spanned_map() {
    let loc = SourceLocation {
      line: 5,
      col: 10,
      start_pos: 50,
      end_pos: 55,
      source_file: "test.lale".to_string(),
    };
    let spanned_str = Spanned::new("42".to_string(), loc);
    let spanned_int = spanned_str.map(|s| s.parse::<i32>().unwrap());

    assert_eq!(spanned_int.node, 42);
    assert_eq!(spanned_int.span.line, 5);
    assert_eq!(spanned_int.span.col, 10);
  }

  #[test]
  fn test_spanned_equality_ignores_location() {
    let loc1 = SourceLocation {
      line: 1,
      col: 1,
      start_pos: 0,
      end_pos: 5,
      source_file: "test1.lale".to_string(),
    };
    let loc2 = SourceLocation {
      line: 10,
      col: 20,
      start_pos: 100,
      end_pos: 105,
      source_file: "test2.lale".to_string(),
    };

    let spanned1 = Spanned::new("same".to_string(), loc1);
    let spanned2 = Spanned::new("same".to_string(), loc2);
    let spanned3 = Spanned::new("different".to_string(), SourceLocation::dummy());

    assert_eq!(spanned1, spanned2);
    assert_ne!(spanned1, spanned3);
  }

  #[test]
  fn test_source_location_dummy() {
    let loc = SourceLocation::dummy();
    assert_eq!(loc.line, 0);
    assert_eq!(loc.col, 0);
    assert_eq!(loc.start_pos, 0);
    assert_eq!(loc.end_pos, 0);
  }

  #[test]
  fn test_spanned_with_vec() {
    let loc = SourceLocation::dummy();
    let spanned_vec = Spanned::new(vec!["a".to_string(), "b".to_string()], loc);

    assert_eq!(spanned_vec.node.len(), 2);
    assert_eq!(spanned_vec.node[0], "a");
    assert_eq!(spanned_vec.node[1], "b");
  }

  #[test]
  fn test_spanned_clone() {
    let loc = SourceLocation {
      line: 3,
      col: 7,
      start_pos: 30,
      end_pos: 40,
      source_file: "test.lale".to_string(),
    };
    let original = Spanned::new("cloned".to_string(), loc);
    let cloned = original.clone();

    assert_eq!(original.node, cloned.node);
    assert_eq!(original.span.line, cloned.span.line);
  }
}
