# Silent Errors — Deep Audit

- **Version:** 0.2.0
- **Audit date:** 2026-11-21
- **Scope:** `src/` — patterns not caught by the `lale-validate` text-scanner.
- **Complements:** `cargo run --bin lale-validate` (0 HIGH / 1 MEDIUM / 138 LOW).

This audit targets the _semantic_ fallbacks that a text-scanner misses: silent
default type fallbacks, `unwrap_or_default()` / `Default::default()` that hide
missing data, database error discards that silently drop symbols or types, and
default `match` arms that keep going instead of crashing. Findings are
classified by the consequence of the silent fallthrough, not merely by the
surface pattern. Several of the scanner's MEDIUM sites are reclassified below,
so the two result sets overlap and must not be added together.

## Summary

| Source                                 | HIGH | MEDIUM | LOW | Total |
| -------------------------------------- | ---- | ------ | --- | ----- |
| `lale-validate` text scanner (current) | 0    | 1      | 138 | 139   |
| Deep audit at audit time               | 1    | 8      | 3   | 12    |
| Deep audit current                     | 0    | 0      | 3   | 3     |

The scanner and deep-audit rows overlap and must not be added together. The
single remaining scanner MEDIUM is `src/main.rs:721`, the compiler's warning
printer — not a fallback.

**Pattern counts across `src/`** (context only; not findings):

| Pattern             | Occurrences |
| ------------------- | ----------- |
| `unwrap_or_default` | 45          |
| `Default::default`  | 1           |
| `Err(_)`            | 39          |
| `let _ =`           | 37          |
| `.ok()`             | 0 calls     |
| `todo!`             | 0           |
| `unimplemented!`    | 8           |
| `unreachable!`      | 33          |

## HIGH

### The interpreter downgraded instruction errors to warnings and continued (fixed)

`src/interpreter.rs`, `execute_block_with_return` (`:3123`). Before the fix, a
dedicated `Instruction::Call` arm and a catch-all arm each executed the
instruction, caught **any** error, printed it, and continued with the next
instruction. They are now one catch-all arm (`:3178`) that propagates with `?`.

Consequently, an out-of-memory during a copy, a type mismatch in an arithmetic
instruction, or any other instruction failure was reported and then ignored. The
function's `Result` return type never carried those errors, although both
callers (`execute_block` at `:3103` and `execute_function_with_args_inner` at
`:3345`) propagate with `?` and would exit non-zero if they ever received one.

**Reproduction before the fix** (`tmp-probe/swallow.lale`):

```lale
fn f(copy s as text) returns nothing
    write "inside f"
end fn

var t as text = "x"
f(t)
write "done"
```

```text
$ cargo run -- run --alloc-fail-at 1 tmp-probe/swallow.lale
Runtime error: allocation failed while copying a text value

Call stack (most recent first):
  1. f_text  at tmp-probe/swallow.lale:6
inside f
done
```

The process exited **0** after printing a runtime error. The failing copy inside
`f` produced no value, `f` continued at the next instruction, and `main`
finished normally.

**Resolution (2026-11-21).** Option 1 was implemented. The two print-and-continue
arms were replaced by one `_` arm that propagates with `?`; a missing `Ret`
operand and an unexpected `CondBr` condition type are now runtime errors.
`execute_block` and `execute_function_with_args_inner` already propagate, so the
driver reports the failure and exits non-zero. The reproduction now exits **1**
with empty stdout. Covered by
`block_execution_rejects_a_missing_return_value`,
`block_execution_rejects_a_non_boolean_branch_condition`,
`block_execution_propagates_a_non_call_instruction_error`, and
`instruction_error_aborts_instead_of_continuing`.

Two further silent fallbacks in the same function have the same consequence:

- **A missing `Ret` operand became a valid-looking return.** `Instruction::Ret`
  (`:3170`) did `values.get(val).cloned()`, producing `None` when the value was
  absent. `execute_function_with_args_inner` (`:3383`) then kept its initial
  `return_value`, which is `Value::Float(0.0)` (`:3321`), so a non-void function
  silently returned `0.0` whatever its declared type.
- **An unexpected branch condition took the else path.** `CondBr` (`:3146`)
  matched int, uint, bool, and optional; `_ => false` treated any other
  condition type as false instead of reporting a runtime error.

**Fix options.**

1. **Propagate the error (correct).** Replace both print-and-continue arms with
   `?`, make a missing `Ret` operand an `Err`, and make an unexpected `CondBr`
   condition an `Err`. `execute_block` and `execute_function_with_args_inner`
   already propagate, so the interpreter driver would report and exit non-zero.
   Blast radius: every instruction error that is currently tolerated becomes
   fatal, so some tests may start failing loudly — which is the intended
   behaviour, but it should land as its own increment.
2. **Abort after the diagnostic (interim).** Keep the printed message and call
   `write_error_and_abort` (`:2632`) instead of continuing. Small and loud, but
   the boundary remains a non-`Result` one.
3. **Document only.** Keep the current behaviour and record it as intended.

Recommendation: option 1, with option 2 as an interim if option 1 is too large
for one change. Option 1 was chosen and implemented (see the resolution above).

## MEDIUM

**Resolution (2026-11-21).** All eight findings were fixed. The descriptions
below record the audit-time behaviour; each site now fails loudly instead of
defaulting or continuing:

- **#1–#2** — a missing `value at` pointee type and a `Builder::store` type
  lookup failure are `ice!` calls, not `I64` defaults.
- **#3** — the symbol-manager query paths `ice!` on a database error;
  `QueryReturnedNoRows` remains the legitimate not-found result.
- **#4** — `end_branch` without `begin_branch` is an `ice!`.
- **#5** — an unresolvable module path is an `ice!` (the graph is built from
  existing files, so discovery has already validated existence).
- **#6** — memory-safety symbol lookups `ice!` on a database error instead of
  skipping the check.
- **#7** — a failed static-string byte store is an `ice!`.
- **#8** — array-literal and fill inference `ice!` when the context supplies no
  array type.

### 1. `value at` defaults its load type to `I64`

`src/ir_gen.rs` `:11270`–`:11273`. The target type is resolved from the
pointer's IR type, then from the symbol table; when both fail, the load type
falls back to `resolved_type`, then to `IrType::I64`:

```rust
let load_type = actual_target
  .clone()
  .unwrap_or_else(|| resolved_type.cloned().unwrap_or(IrType::I64));
```

No diagnostic is emitted. A 1-byte load can therefore become an 8-byte load,
producing a wrong value rather than a compile error. The scanner reports this
site as its one MEDIUM silent `unwrap_or`.

### 2. `Builder::store` emits an `I64` store after a failed type lookup

`src/ir/builder.rs` `:849`–`:864`. The value type comes from
`current_func.and_then(|fid| self.module.try_function(fid).ok())` (`:852`); on
failure it prints a `WARNING` (`:856`–`:861`) and stores as `I64`. Compilation
continues with possibly wrong-typed IR. The scanner reports both the `.ok()` and
the `eprintln!` at this site.

### 3. The symbol manager turns database errors into “does not exist”

`src/semantic_analysis/sqlite_symbol_management.rs`. Five lookup functions
discard the database error and return an empty or absent result. A genuine SQLite
failure (corruption, schema mismatch, I/O error) is then indistinguishable from
a missing symbol:

| Site                                                 | Returns on error                                              | Consequence                                                                                                                                                              |
| ---------------------------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `get_symbol_table` `:977`, `:983`, `:985`            | empty `SymbolTable`                                           | every symbol in the scope looks undefined                                                                                                                                |
| `lookup_function` `:1766`, `:1771`, `:1790`, `:1802` | `None`                                                        | “undefined function” instead of a database failure; note that `query_row`'s `QueryReturnedNoRows` is the legitimate not-found case, so a real error is conflated with it |
| `lookup_function` `:1860`, `:1866`                   | parameter list with rows silently skipped                     | a function appears to have fewer parameters than it has                                                                                                                  |
| `lookup_type` `:2018`, `:2031`                       | `None`                                                        | “unknown type” instead of a database failure                                                                                                                             |
| `lookup_type` `:2034`                                | empty field list                                              | a type with fields looks fieldless to member-access checks                                                                                                               |
| `get_enum_variants` `:2062`, `:2071`–`:2077`         | empty variant list; row errors skipped                        | a valid enum looks variant-less                                                                                                                                          |
| `lookup_var_unit` `:2434`                            | empty all-tables map, ending at `ExprUnit::Unknown` (`:2447`) | unit inference silently reports “unknown”                                                                                                                                |

The same file uses `ice!` for other SQL failures, so the reporting convention
already exists; these five paths are the exception. Because the database is the
single source of truth for symbols, a failure here should be a loud internal
error, not an empty result.

### 4. `end_branch` without `begin_branch` resets the flow state

`src/semantic_analysis/analyzer.rs` `:1695`–`:1701`. When the branch stack is
empty, the analyzer prints
`WARNING: end_branch called without a matching begin_branch` and substitutes
`BranchDefs::default()`. Definite-assignment information for the branch is
therefore silently discarded, which can weaken later diagnostics rather than
crash on an internal invariant violation.

### 5. A module path that cannot be canonicalised is used anyway

`src/semantic_analysis/analyzer.rs` `:5173`–`:5185`. On a canonicalisation
error the analyzer prints a warning (including “may cause module identity
issues”) and continues with the non-canonical path. Module identity is what
`use` resolution and the duplicate-edge checks rely on, so a failure here should
be treated as an internal error, not a warning.

### 6. Memory-safety lookups skip validation on a database error

`src/semantic_analysis/memory_safety.rs` `:104`–`:128`. Two `lookup_var_symbol`
calls warn and return `None` when the lookup fails (`:107`, `:122`). The
`unsafe bitcast` path then skips the source-type, unit, and bit-width checks it
exists to perform. The warning is visible, but the safety check is silently
weakened.

### 7. A failed static-string byte store warns and continues

`src/interpreter.rs` `:924`–`:926`. `alloc_static_string` iterates over the
bytes and, on a store error, prints
`WARNING: alloc_static_string failed to store byte: …` and continues with the
remaining bytes. The resulting static string is partially initialised. A store
inside a just-created region should be unreachable; if it fails, the memory
model is corrupt, and continuing produces a wrong string.

### 8. Array-literal type inference has `I32` / `I64` defaults

`src/ir_gen.rs` `infer_array_type_from_literal` (`:17308`–`:17326`) returns
`IrType::I32` when the literal is empty and when the first element is not a
literal (an identifier, a call, and so on). `generate_array_fill`
(`:17381`–`:17394`) defaults to `IrType::I64` and a count of `1` when no array
type is resolved. In normal use semantic analysis supplies the resolved type, so
these arms are defensive; if one is ever reached, code generation silently
builds a wrongly typed array instead of crashing. Under the project's
“incomplete code crashes” rule they should be `ice!` / `unreachable!`.

## LOW

### 1. `lookup_expr_unit` maps `Unknown` and `Unitless` to the same empty string

`src/ir_gen.rs` `:2794`–`:2813`. The `match` returns a unit string for
`ExprUnit::Unit` and `String::new()` for both `Unitless` and `Unknown`. This is
display-only (`debug` output) and the shape-map limitation is documented in the
code, but the distinction between “no unit” and “unit could not be determined”
is lost.

### 2. `expr_to_string` drops unary operators other than `Neg` and `Not`

`src/semantic_analysis/expression_analysis.rs` `:83`–`:88`. The operator prefix
is `""` for every other unary operator, so an expression written `ref to xs` is
rendered as `xs` in diagnostics. Diagnostic text only; no semantic effect.

### 3. A future suite-level declaration kind would be skipped silently

`src/ir_gen.rs` `:3895`–`:3912`. The suite-declaration loop handles `VarDef` and
`FnDef` and ignores everything else with `_ => {}`. That is currently
unreachable because the grammar admits only `var`/`fn` as suite declarations,
but adding another declaration kind later would drop it without a diagnostic.

## Intentional crashes (`todo!` / `unimplemented!` / `unreachable!`)

These are LOUD by design and are listed only to show remaining incomplete work,
**not** as silent errors. Total: **41** (0 `todo!`, 8 `unimplemented!`, 33
`unreachable!`).

### `unimplemented!` — 8 (all in `src/ast/visitor.rs`, default trait methods)

- `src/ast/visitor.rs:223` — `visit_move_on`.
- `src/ast/visitor.rs:228` — `visit_missing_code`.
- `src/ast/visitor.rs:233` — `visit_release` — must return `T`.
- `src/ast/visitor.rs:238` — `visit_on_exit` — must return `T`.
- `src/ast/visitor.rs:250` — `visit_test_suite`.
- `src/ast/visitor.rs:257` — `visit_test_case`.
- `src/ast/visitor.rs:262` — `visit_allocate` — must return `T`.
- `src/ast/visitor.rs:277` — `visit_match` — must return `T`.

### `unreachable!` — 33

`src/interpreter.rs` (13):

- `:208`, `:231` — `alloc_log` / `dealloc_log` — alignment 8 is always valid.
- `:3698`, `:3727` — checked arithmetic — non-signed-integer type.
- `:3743` — unsigned negation is not a valid Lale operation.
- `:3786`, `:3790`, `:3796`, `:3800`, `:3804` — checked arithmetic — expected
  integer operand / non-integer type.
- `:3813`, `:3817` — checked negation — expected integer operand / non-signed
  type.
- `:5470` — `CallVoid` with a non-external function.

`src/ir/parser.rs` (4):

- `:1005` — `parse_value_instruction` — unknown instruction tag.
- `:1382`, `:1391`, `:1407` — binary / unary / conversion — unknown op.

`src/ir_gen.rs` (5):

- `:1739` — `eval_const` — unknown boolean operator.
- `:3062` — `load_stdlib_into_module` — `StdlibLevel::None` unexpected.
- `:9252` — array introspection member checked above.
- `:9796` — scalar cross product reached IR generation; semantic analysis gates
  it.
- `:11518` — type-query / pointer ops handled by `generate_unary_expr`.

`src/semantic_analysis/analyzer.rs` (8):

- `:2084` — `validate_literal_range` — unknown unsigned type.
- `:2572` — binary result-type selection — unhandled operator/type combination.
- `:11906`, `:11918`, `:11929`, `:11945`, `:11969`, `:11980` — unevaluable
  `#if` / `#when` / `#match` / `#switch` conditions reaching IR generation.

`src/semantic_analysis/const_eval.rs` (3):

- `:354`, `:365`, `:377` — only `Div` / `Rem` (or `Add` / `Sub` / `Mul`) reach
  these arms.

## `.unwrap()` / `.expect()` outside tests

- **Library crate** (`src/lib.rs`) denies `clippy::unwrap_used` and
  `clippy::expect_used` in non-test code via `#![cfg_attr(not(test), deny(…))]`
  (`:13`–`:14`). Every non-test `.unwrap()` / `.expect()` in the library is
  covered by a scoped allow with a documented reason:
  - `src/interpreter.rs` — `log.lock().expect("mutex poisoned")` (thread-local
    mutex poisoning), inline-allowed at each site.
  - `src/ir/builder.rs`, `src/ir/function.rs` — “Invariant: …” `.expect()` on
    builder/function invariants.
  - `src/ir_gen.rs:12606` — `.unwrap()` guarded by `len() == 1`, with
    `#[allow(clippy::unwrap_used)]`.
  - `src/semantic_analysis/sqlite_symbol_management.rs` —
    `.prepare_cached(…).expect("Failed to prepare …")` and
    `.execute(…).expect("…")`, each method carrying
    `#[allow(clippy::expect_used)]` (“panic indicates corruption”).
- **Binary crate** `src/main.rs` is a _separate_ crate not covered by the
  library's deny and contains two `.expect()` calls with no individual allow:
  - `src/main.rs:581` — `compilation_order().expect("No cycles (already checked)")`.
  - `src/main.rs:658` — `graph.get(module_id).expect("Module exists")`.

  Both crash loudly with a documented reason, so they are not silent fallbacks —
  but they sit outside the crate-wide deny scope, which is worth noting.

## Notes

- The previous audit's only remaining finding — `define_symbol` discarding the
  real database error — is **resolved**. `define_symbol` now propagates the
  underlying error.
- The two hex parses (`analyzer.rs`, `unit_analysis/mod.rs`) now spell the
  `Option` out instead of using `.ok()`, with a scoped
  `#[allow(clippy::manual_ok_err)]` explaining why. The parse cannot fail (the
  grammar validates the literal), so `None` remains the documented contract.
- At audit time, the scanner's 11 MEDIUM patterns reconciled as follows: one
  silent `unwrap_or`, three `.ok()` discards, and seven `eprintln!` warnings
  (one of which, `src/main.rs:721`, is the warning printer). All but the printer
  have been removed.
- The scanner's 138 LOW patterns are mostly informational: the parser builders'
  `content_location.unwrap_or(fallback_location)` and similar lookups preserve
  the contract that a fallback location is acceptable. They were reviewed by
  category rather than individually.
- The 37 `let _ =` sites are dominated by IR-builder calls whose value is
  genuinely unused (for example `call_named("write", …)`), plus two intentional
  database bootstrap discards documented in `sqlite_symbol_management.rs`.
- The `if let Err(e) = self.symbols.define_function(…) { self.add_error(…) }`
  sites throughout `analyzer.rs` were re-checked: every one reports before
  continuing. No bare `return;` was found that skips a validation without a
  prior `add_error`; the `return;` sites are guard clauses (built-ins handled
  elsewhere, non-array types, non-literal values checked at run time,
  non-shared storage) or follow a diagnostic.
- The 149 wildcard `_ =>` arms were triaged. All but the ones listed above are
  predicate contracts (`_ => None`, `_ => false`) or “nothing to do” arms in
  destroy/clear/collect helpers, which are correct by definition.
- No `todo!` macros remain in `src/`. Remaining incomplete work is expressed as
  `unimplemented!` (visitor trait defaults) and `unreachable!` (defensive
  invariants).
- The HIGH finding and all eight MEDIUM findings were fixed in the same session.
  The scanner baseline moved from 0 HIGH / 11 MEDIUM / 139 LOW to
  0 HIGH / 1 MEDIUM / 138 LOW; the remaining MEDIUM is the compiler's warning
  printer (`src/main.rs:721`), not a fallback. The deep-audit state is now
  0 HIGH / 0 MEDIUM / 3 LOW.
