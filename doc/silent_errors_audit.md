# Silent Errors — Deep Audit

- **Version:** 0.4.0
- **Audit date:** 2026-12-30
- **Scope:** `src/` — patterns not caught by the `lale-validate` text-scanner.
- **Complements:** `cargo run --bin lale-validate` (0 HIGH / 1 MEDIUM / 155 LOW).

This audit targets the _semantic_ fallbacks that a text-scanner misses: silent
default type fallbacks, `unwrap_or_default()` / `Default::default()` that hide
missing data, database error discards that silently drop symbols or types, and
default `match` arms that keep going instead of crashing. Findings are
classified by the consequence of the silent fallthrough, not merely by the
surface pattern. Several of the scanner's MEDIUM sites are reclassified below,
so the two result sets overlap and must not be added together.

The previous audit covered v0.3.1 (2026-12-28). Its findings and resolutions are
preserved below as history. The v0.4.0 audit focused on the new output
formatting code (LDP-0014): the runtime formatting module, packed-format-spec
decoding, descriptor access, semantic validation helpers, and IR-generation
fallbacks. All earlier fixes remain in place. Three new LOW defensive fallbacks
were found and fixed in the same session; no HIGH or MEDIUM findings remain.

## Summary

| Source                                           | HIGH | MEDIUM | LOW | Total |
| ------------------------------------------------ | ---- | ------ | --- | ----- |
| `lale-validate` text scanner (current, post-fix) | 0    | 1      | 155 | 156   |
| Deep audit at audit time (v0.2.0, historical)    | 1    | 8      | 3   | 12    |
| Deep audit after v0.2.0 fixes (historical)       | 0    | 0      | 3   | 3     |
| Deep audit at v0.3.1 audit time (before fixes)   | 0    | 9      | 16  | 25    |
| Deep audit after v0.3.1 fixes (historical)       | 0    | 0      | 0   | 0     |
| Deep audit at v0.4.0 audit time (before fixes)   | 0    | 0      | 3   | 3     |
| Deep audit current (v0.4.0, after fixes)         | 0    | 0      | 0   | 0     |

The scanner and deep-audit rows overlap and must not be added together. The
single remaining scanner MEDIUM is `src/main.rs:868`, the compiler's warning
printer — not a fallback. The current deep audit has no remaining findings: all
v0.4.0 LOW findings were fixed on 2026-12-30, and all earlier findings remain
fixed. The descriptions in
[Findings at v0.4.0](#findings-at-v040-2026-12-30) and
[Findings at v0.3.1](#findings-at-v031-2026-12-28) are retained as history and
their line numbers refer to the audit-time tree before those fixes.

**Pattern counts across `src/`** (context only; not findings; greps include unit
tests and comments where noted):

| Pattern             | Occurrences                                   |
| ------------------- | --------------------------------------------- |
| `unwrap_or_default` | 37                                            |
| `Default::default`  | 1                                             |
| `Err(_)`            | 45                                            |
| `let _ =`           | 36                                            |
| `.ok()`             | 0 calls (4 textual matches are comments/docs) |
| `todo!`             | 0                                             |
| `unimplemented!`    | 14                                            |
| `unreachable!`      | 42                                            |

## Findings at v0.4.0 (2026-12-30)

**HIGH:** none. **MEDIUM:** none.

### LOW

#### L1. Packed formatting flags decoded reserved bit patterns as defaults

`src/output_format.rs` `FormatOptions::from_packed` mapped an unknown format-kind
code to `FormatKind::Default` and unknown alignment/sign codes to `None`/`None`.
A corrupt or future flag word would therefore silently format with different
layout instead of reporting an internal ABI error. **Resolution:** `from_packed`
now returns `Result` and rejects reserved kind/alignment/sign codes; the three
interpreter formatting hooks propagate the error through the normal runtime
error path. **Severity: LOW.**

#### L2. Unsupported format kinds silently fell back to decimal/default

`format_signed` and `format_unsigned` mapped an unexpected format kind to
`FormatKind::Decimal`, and `render_shortest_float` mapped unexpected kinds to
the legacy default path. Semantic validation rejects such combinations, so these
were defensive only, but a compiler bug would have silently changed output rather
than failing. **Resolution:** the integer and float entry points now return an
error for inapplicable kinds, and the internal kind matches are explicit.
**Severity: LOW.**

#### L3. Malformed descriptor length silently read as zero bytes

`descriptor_bytes` in `src/interpreter.rs` mapped an unexpected descriptor length
field type to `0`, producing empty formatted text from a malformed runtime
descriptor. **Resolution:** it now returns an error naming the invalid length
field; the pointer-field arm already failed explicitly. **Severity: LOW.**

### v0.4.0 resolution summary (2026-12-30)

All three findings (L1–L3) were fixed in the same session. The v0.4.0 changes
also introduced 17 scanner LOW `unwrap_or` sites during development; they were
reviewed and replaced with explicit `match`/default helpers, so the scanner
returned to its v0.3.1 baseline of 0 HIGH / 1 MEDIUM / 155 LOW. Formatting
resource rejections, allocation failures, invalid modifier values, and malformed
descriptors all fail through normal errors; no new silent semantic fallback
remains.

## Findings at v0.3.1 (2026-12-28)

**HIGH:** none.

**Resolution (2026-12-28):** all 9 MEDIUM and 16 LOW findings below (including
the three pre-existing v0.2.0 LOWs) were fixed in the same session. The
descriptions preserve the audit-time behaviour; line numbers refer to the
pre-fix tree. A summary of the fixes is at the end of this section.

### MEDIUM

#### M1. Database failures are still downgraded to “not found” or empty results

`SqliteSymbolManager` now `ice!`s on database errors in the lookup paths fixed
in v0.2.0 (`lookup_function`, `lookup_type`, `lookup_var_symbol`,
`get_symbol_table`), but many auxiliary methods and callers still turn a
`rusqlite` error into a normal-looking absence or default:

- `is_variable_defined` (`sqlite_symbol_management.rs:2205`, `:2220`, `:2240`,
  `:2255`), `is_local_variable` (`:2924`), `is_parameter_in_current_function`
  (`:2946`), `module_exists` (`:3069`), `is_module_parsed` (`:3082`), and
  `is_module_analyzed` (`:3094`) use `query_row(...).unwrap_or(0)` /
  `unwrap_or(false)` or `Err(_) => return false`. A database error makes an
  existing symbol or module look absent, or makes a parsed/analyzed module look
  unparsed.
- `update_symbol_unit` (`:3000`) uses `execute(...).unwrap_or(0)`; the error
  makes `rows_updated == 0`, so the code falls through to the **global-scope**
  `UPDATE` and can update a different symbol’s unit.
- `define_function` (`:1375-1380`) and `define_variable` (`:1490-1496`) map any
  `stmt.execute` error to “already defined in this scope”, hiding the real
  database failure.
- `init_schema` (`:386-392`) prints `ERROR: Failed to initialize SQLite schema`
  with `eprintln!` and continues; subsequent queries then fail with unrelated
  errors.
- Callers discard the `Result` from the symbol manager: `analyzer.rs:1345`,
  `:1384`, `:1493`, `:2410`, `:2418`, `:3079`, `:3297`, `:5373`, `:6517`,
  `:6962`, `:7209`, `:7250`, `:10841`, `:11736`, `:11763`, `:11793`,
  `:14655`, `:16069`; `ir_gen.rs:1765`, `:3190`; and
  `lexicon_effects.rs:403-408` (`matches!` treats an `Err` as “not an import”).
  The consequences range from false “undefined variable/function/type”
  diagnostics to skipped constant checks, empty function-scope tables, and
  missed private/export visibility; a corrupted or failing database is still
  indistinguishable from missing data.

**Consequence:** a real database failure continues compilation with missing
symbols or wrong-scope updates instead of crashing. This is the same class as
the fixed v0.2.0 MEDIUM #3, but at auxiliary lookups and callers. **Severity:
MEDIUM.**

#### M2. `GetFieldPtr` prints a DEBUG line and yields a null pointer on a missing field

`src/interpreter.rs:6956-6973`. When `field_value_and_size` is `None` (base is
not a struct, the field index is out of range, or `type_size` fails), the
handler executes:

```rust
eprintln!(
  "[DEBUG GetFieldPtr] Struct '{}': no field at byte_offset={}",
  struct_name, byte_offset
);
values.insert(*dst, Value::Pointer(0));
```

The sibling arms in the same `match` use `ice!`. A null pointer is inserted and
execution continues; later loads/stores through it operate on the wrong memory.
This is also a leftover debug print in production. **Severity: MEDIUM.**

#### M3. `__lale_read_line` turns a stdin read error into an empty line

`src/interpreter.rs:2693-2697`:

```rust
let mut input = String::new();
if std::io::stdin().read_line(&mut input).is_err() {
  input = String::new();
}
```

An I/O failure is indistinguishable from end-of-file or an empty input line;
the program receives `""` and continues. The extern should return `Err` with
the I/O message. **Severity: MEDIUM.**

#### M4. Unwind cleanup reuses a stale value when the reload fails

`src/interpreter.rs:2975-2984` (`run_unwind_cleanup`): for a dynamic-array or
lexicon cleanup entry, `load_value_at(...)` is matched with
`Err(_) => entry.value.clone()`. If the stored descriptor cannot be reloaded,
the stale captured snapshot is destroyed instead of reporting the corrupt
cleanup entry; this can double-free or leak memory while already unwinding.
**Severity: MEDIUM.**

#### M5. Unknown binary-operator spellings become a different operator

`src/ast/expr_parser.rs:138`, `:145`, `:150`, `:159`. The operator group matches
use catch-all arms (`_ => BinaryOp::Eq`, `BinaryOp::Lt`, `BinaryOp::Add`,
`BinaryOp::Mul`) instead of returning an error. The grammar currently supplies
only the handled spellings, but any grammar addition or tokenizer drift
silently miscompiles an expression (for example an unknown comparison spelling
becomes `<`). The outer match already returns
`Err("Unknown binary operator ...")` at `:167`; the inner arms should do the
same. **Severity: MEDIUM.**

#### M6. The IR text parser silently accepts malformed input

`src/ir/parser.rs`:

- `parse_module` (`:69-74`) enforces only the `; ir-version:` header; a missing
  `; Module:` header leaves `module_name` empty.
- `ConstBool` parsing (`:1545-1548`) does `val == "true"`, so any other token
  (`"false"`, `"tru"`, `"1"`) is accepted; `"tru"` becomes `false`.
- `parse_func_ref` (`:1631-1644`) turns an unresolved `@name` into
  `FuncRef::External(name)`; a missed internal function becomes an external
  call instead of a parse error.
- Unknown leading linkage/modifier words are ignored in `parse_global`
  (`:695-707`) and `start_function` (`:770-781`), silently choosing internal
  linkage.
- Trailing tokens after a global/instruction line are not rejected in the
  production path: the `assert!(cursor.at_end())` checks exist only in tests
  (`:1782`, `:1803`), and production line parsing does not enforce them.

The round-trip for compiler-generated text remains lossless, but a malformed
external IR document can be accepted as a plausible module rather than rejected
(the IR is the AOT branch’s contract). **Severity: MEDIUM.**

#### M7. Missing struct definitions silently produce empty payload and cleanup sets

`src/ir_gen.rs:1182-1192` (`enum_variant_payload_fields`) and `:1366-1379`
(`collect_text_allocas`) use
`self.builder.module().struct_def(...).map(...).unwrap_or_default()`. Every enum
variant and struct is registered with a `StructDef` (variant structs at
`:17286-17328`), so a missing definition is an invariant violation:

- `enum_variant_payload_fields` returns an empty payload field list, silently
  skipping destructor/ownership handling for the variant’s owned fields.
- `collect_text_allocas` returns no text pointers, so frame cleanup frees
  nothing for that struct’s text fields.

Both should be `ice!` rather than defaulting to “no fields”. **Severity:
MEDIUM.**

#### M8. Module resolver still falls back to a non-canonical path

`src/semantic_analysis/module_resolver.rs:520-522` and `:561-562`:

```rust
let canonical_path = root_path
  .canonicalize()
  .unwrap_or_else(|_| root_path.to_path_buf());
...
let canonical_target = target_path.canonicalize().unwrap_or(target_path.clone());
```

Module identity, duplicate-dependency suppression, and the dependency order
depend on canonical paths. The v0.2.0 MEDIUM #5 fixed the analyzer’s `use`
path, but the graph builder still keeps the raw path on a canonicalisation
error, so a failure can produce two identities for one file or a stale edge
instead of an internal error. **Severity: MEDIUM.**

#### M9. Reference-origin tracking treats a missing declared type as an empty type

`src/semantic_analysis/analyzer.rs:8454-8456`:

```rust
let declared = target_declared_type.clone().unwrap_or_default();
self.track_reference_origin_from_value(target_name, &assign.value, &declared);
```

An empty type fails the `is_reference_typed_str` test inside
`track_reference_origin_from_value` and clears the tracked origin, weakening
reference-origin/freeze tracking for that assignment. The missing declared type
should be an error/`ice!`, not an empty string. **Severity: MEDIUM.**

### LOW (new in v0.3.1 — items 4–16)

#### 4. Missing type layout renders `"?"` in output

`src/ir_gen.rs:18608-18610` (`generate_struct_json`) and `:18792-18794`
(composite value formatting) emit `const_string("?")` when
`type_layouts`/`struct_def` does not contain the type. This is output/display
only, but a wrong layout silently produces `?` instead of a diagnostic.

#### 5. Exit-path walkers skip several constructs

`src/exit_paths.rs:233`, `:261`, `:363`, `:448` use `_ => {}` and the statement
list around `:535-560` treats constructs such as `Switch`, `UnsafeDecl`,
`LexiconAssign`/`LexiconRemove`, `TestSuite`, and `Match` as empty. Transitive
exit paths inside them are silently missed; the report is diagnostic-only but
incomplete.

#### 6. IR verifier ignores instructions outside its checked set

`src/ir/verifier.rs:464-466` has a catch-all `_ => { /* Other instructions are
 generally type-safe by construction */ }`. The verifier checks only a subset of
instructions (and `Call` is not type-checked), so malformed IR for any other
instruction silently passes verification.

#### 7. AST builder silently drops extra range expressions and empty `then` branches

`src/ast/builder.rs:2131-2134`: a fourth or later `expression` in `build_range`
hits `_ => {}` and is discarded while `expr_count` increments. `:1579`:
`branches.first().cloned().unwrap_or_default()` supplies an empty `then` branch
when the condition list exists but the branch list is empty. Both hide malformed
source shape instead of reporting a builder error.

#### 8. Stored-constant parsing turns a corrupt row into “not constant”

`src/semantic_analysis/const_value.rs:113-124` (`ConstValue::from_db`) returns
`None` on an unknown tag or a failed numeric parse. A corrupted `const_value`
row therefore looks like a perfectly ordinary “not constant” variable, losing
constant folding and its safety checks.

#### 9. A huge extent silently becomes an unknown unit

`src/semantic_analysis/unit_computer.rs:484-487`: `i64::try_from(extent)` maps
`Err(_)` to `ExprUnit::Unknown`. An extent larger than `i64::MAX` makes a
computed unit silently disappear from diagnostics and `debug` output rather than
being reported.

#### 10. The `read` extern discards memory-store errors

`src/interpreter.rs:2449` and `:2465` iterate over bytes read from stdin or a
file handle and do `let _ = mem.store(...)`. If a store fails, the number of
bytes read is still returned as if the buffer was filled. (`MemoryManager::store`
normally creates regions, so this is defensive, but it hides a failed write.)

#### 11. Lexicon insertion treats every copy/planning error as ordinary failure

`src/interpreter.rs:4157`, `:4184`, `:4211`. The code maps all `Err`s from
`lexicon_copy_value_typed`, `deep_copy_value`, and `planned_entries_capacity` to
`Ok(false)`. LDP-0005 §2.2 specifies failed allocation as an ordinary insertion
failure; other errors (invalid descriptor/type, arithmetic overflow) become
indistinguishable from a normal “could not insert” result.

#### 12. `LALE_LOG_LEVEL` treats a non-Unicode value as unset

`src/interpreter.rs:2209`: `std::env::var("LALE_LOG_LEVEL").unwrap_or_default()`
maps both “not set” and “set but not valid Unicode” to `""`, which selects the
default `log` level. The function comment says anything else is an error.

#### 13. The Mach clock ignores `mach_timebase_info` failure

`src/interpreter.rs:2172-2175`: the return code of `mach_timebase_info(&mut
info)` is ignored. If it fails, `numer` and `denom` stay zero, causing a
division-by-zero panic in the `u128` expression instead of an `Err` (the
interpreter extern path at `:2785` does check the return code).

#### 14. Lexicon effect summaries default missing callees/roots to “no effects”

`src/semantic_analysis/lexicon_effects.rs:470-479`: a call edge whose callee is
neither in `summaries` nor an import is skipped (`continue`), and `:556` returns
`summaries.get(root).cloned().unwrap_or_default()`. A missing summary is treated
as no mutations/replacements instead of the conservative unknown summary,
potentially missing frozen/traversal diagnostics.

#### 15. Empty type-string defaults suppress downstream analyzer checks

`src/semantic_analysis/analyzer.rs`: `effective_path_type(path).unwrap_or_default()`
(`:3562`), `lookup_var_type(global).unwrap_or_default()` (`:3712`), similar
defaults at `:4047`, `:8540`, `:12306`, and
`dynamic_array_element_type(...).unwrap_or_default()` (`:13078-13079`). An empty
string makes guards such as `!type.is_empty()` false and makes `lookup_type("")`
return `None`; checks such as the private-field check at `:8540` and the
traversal-write check at `:3562` are skipped instead of reporting the unresolved
type.

#### 16. Stdlib signature loading skips unreadable files

`src/semantic_analysis/analyzer.rs:15543`:
`if let Ok(stdlib_source) = fs::read_to_string(stdlib_path)` silently skips the
file (and its dependency chain) on a read/permission error. This helper path
(`analyze_ast_with_stdlib`) then analyzes user code without the expected stdlib
signatures; a missing file is already skipped silently at `:15538` as well.

### v0.3.1 resolution summary (2026-12-28)

- **M1** — SQLite query/execute errors now `ice!` in the auxiliary methods and
  callers; `QueryReturnedNoRows` remains legitimate “absent”, unique-constraint
  violations are distinguished from other DB errors, and schema initialisation
  fails loudly. Analyzer/IR-generation callers no longer swallow `Result`s.
- **M2–M4** — `GetFieldPtr` now `ice!`s on a missing field and the debug print
  is removed; `__lale_read_line` propagates stdin I/O errors; unwind cleanup
  `ice!`s if a cleanup entry cannot be reloaded.
- **M5** — the expression parser rejects unknown operator spellings in each
  operator group.
- **M6** — the IR parser now requires the `; Module:` header, validates
  `ConstBool` tokens, and rejects trailing tokens on globals, instructions,
  structs, externs, and function headers. (`@name` unresolved to an external
  function is specified IR behaviour, and unknown modifiers already errored;
  those two audit subclaims were corrected rather than changed.)
- **M7** — missing enum-variant/struct definitions in IR generation now `ice!`
  instead of defaulting to empty payload/cleanup sets.
- **M8** — module graph construction returns `PathCanonicalizationFailed` on a
  canonicalisation error; the synthetic `<stdin>` root is the only allowed
  non-filesystem path.
- **M9** — reference-origin tracking skips the update when the target has no
  declared type instead of passing an empty type that clears the origin.
- **LOW 1–3** — `lookup_expr_unit` returns `Option<String>` to distinguish
  unknown from unitless; `expr_to_string` renders every `UnaryOp`; the
  suite-declaration loop `ice!`s on an unexpected declaration kind.
- **LOW 4–16** — missing layouts/unsupported composites `ice!` (with a new
  `Reference` formatting arm); exit-path walking covers all AST constructs;
  the IR verifier handles every instruction with generic operand/destination
  checks; malformed range/if shapes are builder errors; stored constants are
  parsed strictly; huge units record a diagnostic; read-byte stores propagate
  errors; lexicon insertion distinguishes allocation failure from other errors;
  `LALE_LOG_LEVEL` rejects non-Unicode values; the Mach timebase failure is
  checked; lexicon effect summaries treat unknown callees conservatively and
  `is_import` crashes on DB errors; empty type-string defaults were replaced
  with `Option` handling; unreadable stdlib files fail loudly.

## Historical HIGH finding (v0.2.0 — resolved)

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

## Historical MEDIUM findings (v0.2.0 — all resolved)

**Resolution (2026-11-21).** All eight findings were fixed. (Line numbers in
this historical section refer to v0.2.0.) The descriptions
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

## Pre-existing LOW findings (v0.2.0 — items 1–3, fixed at v0.3.1)

### 1. `lookup_expr_unit` maps `Unknown` and `Unitless` to the same empty string

`src/ir_gen.rs` `:3368`–`:3372`. The `match` returns a unit string for
`ExprUnit::Unit` and `String::new()` for both `Unitless` and `Unknown`. This is
display-only (`debug` output) and the shape-map limitation is documented in the
code, but the distinction between “no unit” and “unit could not be determined”
is lost.

### 2. `expr_to_string` drops unary operators other than `Neg` and `Not`

`src/semantic_analysis/expression_analysis.rs` `:84`–`:92`. The operator prefix
is `""` for every other unary operator, so an expression written `ref to xs` is
rendered as `xs` in diagnostics. Diagnostic text only; no semantic effect.

### 3. A future suite-level declaration kind would be skipped silently

`src/ir_gen.rs` `:4577`–`:4592` (`_ => {}` at `:4592`). The suite-declaration
loop handles `VarDef` and `FnDef` and ignores everything else with `_ => {}`.
That is currently unreachable because the grammar admits only `var`/`fn` as
suite declarations, but adding another declaration kind later would drop it
without a diagnostic.

## Intentional crashes (`todo!` / `unimplemented!` / `unreachable!`)

These are LOUD by design and are listed only to show remaining incomplete work,
**not** as silent errors. Total: **51** (0 `todo!`, 12 `unimplemented!`, 39
`unreachable!` macro calls; 40 textual matches including one comment).

### `unimplemented!` — 12 (all in `src/ast/visitor.rs`, default trait methods)

- `src/ast/visitor.rs:198` — `visit_lexicon_assign`.
- `src/ast/visitor.rs:204` — `visit_lexicon_remove`.
- `src/ast/visitor.rs:239` — `visit_move_on`.
- `src/ast/visitor.rs:244` — `visit_missing_code`.
- `src/ast/visitor.rs:249` — `visit_release` — must return `T`.
- `src/ast/visitor.rs:254` — `visit_on_exit` — must return `T`.
- `src/ast/visitor.rs:266` — `visit_test_suite`.
- `src/ast/visitor.rs:273` — `visit_test_case`.
- `src/ast/visitor.rs:278` — `visit_allocate` — must return `T`.
- `src/ast/visitor.rs:293` — `visit_match` — must return `T`.
- `src/ast/visitor.rs:407` — `visit_lexicon_literal`.
- `src/ast/visitor.rs:413` — `visit_key_in`.

### `unreachable!` — 39 macro calls

`src/interpreter.rs` (11):

- `:6093`, `:6122` — checked arithmetic — non-signed / non-unsigned integer
  type.
- `:6138` — unsigned negation is not a valid Lale operation.
- `:6181`, `:6185`, `:6191`, `:6195`, `:6199` — checked arithmetic — expected
  integer operand / non-integer type.
- `:6208`, `:6212` — checked negation — expected integer operand / non-signed
  type.
- `:8294` — `CallVoid` with a non-external function.

`src/ir/parser.rs` (4):

- `:1049` — `parse_value_instruction` — unknown instruction tag.
- `:1536`, `:1545`, `:1561` — binary / unary / conversion — unknown op.

`src/lexicon.rs` (6):

- `:591` — indexed insertion must have an existing index when no rebuild is
  planned.
- `:621` — removed slot must exist in the index.
- `:642` — a lexicon with `live > SMALL_LIMIT` must have an index.
- `:776`, `:801`, `:820` — lexicon slot index exceeds the `u32` encoding.

`src/ir_gen.rs` (6):

- `:1998` — unknown boolean operator in `eval_const`.
- `:3683` — `load_stdlib_into_module` — `StdlibLevel::None` unexpected.
- `:12422` — array introspection member checked above.
- `:12915` — `⊘` is array-only; semantic analysis gates scalar operands.
- `:12952` — scalar cross product reached IR generation; semantic analysis gates
  it.
- `:14714` — type-query / pointer ops handled by `generate_unary_expr`.

`src/semantic_analysis/analyzer.rs` (8):

- `:2489`, `:2986` — type/operator arm expected not to be reached.
- `:16385`, `:16397`, `:16408`, `:16424`, `:16448`, `:16459` — unevaluable
  `#if` / `#when` / `#match` / `#switch` conditions reaching IR generation.

`src/semantic_analysis/const_eval.rs` (3):

- `:571`, `:582`, `:594` — only `Div` / `Rem` (or `Add` / `Sub` / `Mul`) reach
  these arms.

`src/semantic_analysis/type_compatibility.rs` (1):

- `:444` — a lexicon `TypeName` with a value type must carry a key type.

## `.unwrap()` / `.expect()` outside tests

- **Library crate** (`src/lib.rs`) denies `clippy::unwrap_used` and
  `clippy::expect_used` in non-test code via `#![cfg_attr(not(test), deny(…))]`
  (`:13`–`:14`). Every non-test `.unwrap()` / `.expect()` in the library is
  covered by a scoped allow with a documented reason:
  - `src/interpreter.rs` — `log.lock().expect("mutex poisoned")` / similar
    thread-local mutex poisoning, inline-allowed at each site.
  - `src/ir/builder.rs`, `src/ir/function.rs` — “Invariant: …” `.expect()` on
    builder/function invariants.
  - `src/ir_gen.rs:15783` — `.unwrap()` guarded by `len() == 1`, with
    `#[allow(clippy::unwrap_used)]`.
  - `src/semantic_analysis/module_resolver.rs:257` — `.unwrap()` guarded by
    `position()` on a value already found in `rec_stack`.
  - `src/semantic_analysis/sqlite_symbol_management.rs` —
    `.prepare_cached(…).expect("Failed to prepare …")` and
    `.execute(…).expect("…")`, each method carrying
    `#[allow(clippy::expect_used)]` (“panic indicates corruption”).
- **Binary crate** `src/main.rs` is a _separate_ crate not covered by the
  library's deny and contains two `.expect()` calls with no individual allow:
  - `src/main.rs:661` — `compilation_order().expect("No cycles (already checked)")`.
  - `src/main.rs:743` — `graph.get(module_id).expect("Module exists")`.

  Both crash loudly with a documented reason, so they are not silent fallbacks —
  but they sit outside the crate-wide deny scope, which is worth noting.

## Notes

- **Previous findings:** all previous findings are resolved. The v0.2.0 HIGH
  and eight v0.2.0 MEDIUM findings remained fixed during the v0.3.1 and v0.4.0
  audits; the three v0.2.0 LOW findings and all 9 v0.3.1 MEDIUM and 13 v0.3.1
  LOW findings were fixed on 2026-12-28, and the three v0.4.0 LOW findings (L1–L3)
  were fixed on 2026-12-30 (see the resolution summaries above). The historical
  descriptions and audit-time line numbers are retained.
- **Scanner counts (post-fix):** `lale-validate` reports 0 HIGH / 1 MEDIUM /
  155 LOW. The single MEDIUM is `src/main.rs:868` (the warning printer), not a
  fallback. LOW is 143 silent `unwrap_or` + 12 `let _ =`; the scanner classifies
  the `unwrap_or_else(|e| ice!(...))` guards as informational LOW.
- **`.ok()`:** 0 calls. The four textual matches are scanner
  documentation/comments (`src/bin/validate.rs`) and the documented hex-parse
  `Option` spellings (`src/unit_analysis/mod.rs:105`,
  `src/semantic_analysis/analyzer.rs:537`).
- **`unwrap_or_default()` (37):** remaining occurrences were reviewed by
  category: comment/doc-node content, fallback source locations, display column
  widths, path/label fallbacks, and genuinely optional lookups are benign. The
  v0.4.0 additions in the formatting/output paths are unit/label fallbacks; no
  non-benign site remains. Earlier non-benign audit sites (M1, M8, M9 and LOW
  #8–#9, #14–#15) were replaced with `Option` handling or `ice!`; no
  `get_all_symbol_tables().unwrap_or_default()` callers remain.
- **`let _ =` (36; scanner flags 12):** dominated by IR-builder calls whose value
  is genuinely unused (`call_named("write", …)`), diagnostic writes, and
  documented best-effort database bootstrap/migrations. The interpreter `read`
  byte-store discards (LOW #10) now propagate errors.
- **Wildcard arms:** 584 `_ =>` occurrences across `src/` (grep count, includes
  unit tests). They were triaged; the meaningful silent skips found by the
  v0.3.1 and v0.4.0 audits were fixed. The rest are predicate contracts
  (`_ => None`, `_ => false`) or “nothing to do” arms in destroy/clear/collect
  helpers.
- **Database bootstrap/migrations:** `sqlite_symbol_management.rs` uses
  documented best-effort discards for idempotent schema migrations and
  type-field persistence; genuine migration failures are not distinguished from
  the expected “duplicate column” errors. This is noted here rather than counted
  as a separate finding.
- **Stdlib cache:** `src/stdlib_cache.rs` deliberately treats every cache
  read/parse/key failure as a cache miss and rebuilds the prelude (documented
  optimisation at the file header); this is not a silent fallback.
- **Round-trip:** `src/ir/printer.rs` is exhaustive over instructions, constants,
  and types and uses `ice!`; `src/ir/parser.rs` returns `Err` for unknown
  opcodes, malformed constants, missing module headers, and trailing tokens. An
  unresolved `@name` remains `FuncRef::External` per the IR specification.
- **`todo!`:** 0. Remaining incomplete work is expressed as `unimplemented!`
  (14 visitor trait defaults) and `unreachable!` (42 defensive invariants).
- **v0.2.0 history:** the HIGH finding and all eight MEDIUM findings were fixed
  in the 2026-11-21 session; the scanner baseline then moved from
  0 HIGH / 11 MEDIUM / 139 LOW to 0 HIGH / 1 MEDIUM / 138 LOW. **v0.3.1
  history:** all 25 deep-audit findings were fixed on 2026-12-28; the post-fix
  scanner baseline is 0 HIGH / 1 MEDIUM / 147 LOW and the deep-audit state is
  0 HIGH / 0 MEDIUM / 0 LOW. **v0.4.0 history:** the 3 new LOW findings (L1–L3)
  were fixed on 2026-12-30; the scanner baseline is 0 HIGH / 1 MEDIUM / 155 LOW
  and the deep-audit state is 0 HIGH / 0 MEDIUM / 0 LOW.
