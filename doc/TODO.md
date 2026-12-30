<img src="lale-logo.jpg" align="right" alt="Logo" width="200">

# Lale Compiler — TODO and Future Work

Each work item carries a stable `[T-###]` identifier. IDs are assigned once and
never reused or renumbered when neighboring items are added or removed — reference
an item from `roadmap.md` (or any other document) by its `[T-###]` ID rather than
by its position in this list. The numbered prefixes and section ordering are
convenience only and may change.

## Recommended resolution order — dependencies first (a prerequisite always precedes its dependent), then effort (easiest first within each tier)

1. ✅ ~~LSP keyword list update~~ — Trivial (<2 h)
2. ✅ ~~Comment representation decision~~ — Small (~0.5 d)
3. ✅ ~~Euclidean remainder for negative operands~~ — Small (~0.5 d)
4. ✅ ~~`abs` of a signed minimum~~ — Small (~0.5–1 d) — [T-006]
5. ✅ ~~Symbol table oddities (FK fix)~~ — Small (~0.5–1 d)
6. ✅ ~~Multiple trailing comments~~ — Small (~0.5–1 d) — _after #2_
7. ✅ ~~Compile-time `allocate`/`release` pairing lint~~ — Small (~1 d)
8. LSP code actions — Small (~1–2 d)
9. ✅ ~~Nested field-assignment target diagnostics~~ — Small (~0.5–1 d) — [T-048]
10. ✅ ~~A failing `assert` aborts with an interpreter error instead of its message~~ — Small (~0.5 d) — [T-053]
11. ✅ ~~An enum payload that is a struct with more than one `text` leaks all but the first~~ — Small (~0.5–1 d) — [T-054]
12. ✅ ~~Struct-field assignment aliases a stored value and leaks the old field~~ — Small (~0.5–1 d) — [T-055]
13. `pointer to` behind `unsafe` — Small–Medium (~1–2 d)
14. Integer `^` stores a float under an integer result type — Small–Medium (~1–2 d) — [T-005]
15. ✅ ~~Dependency-module semantic diagnostics are dropped~~ — Small–Medium (~0.5–1 d) — [T-045]
16. ✅ ~~`#unit of` over any expression~~ — Medium (~1–2 d) — [T-046]
17. Reciprocal unit spellings — Medium (~1–2 d) — [T-047] — _after #16_
18. ✅ ~~Enum payload tagged-union layout~~ — Medium (~2–4 d) — [T-044] — _unblocked enum-variant array fields_
19. User-specified numeric formatting — Medium (~2–4 d)
20. Compile-time `#when` / `#match` / `#switch` — Medium (~2–4 d)
21. Named arguments for type constructors — Medium (~2–4 d)
22. LSP go-to-definition (cross-file) — Medium (~2–4 d)
23. LSP go-to-references — Medium (~2–4 d)
24. LSP rename symbol — Medium (~2–3 d) — _after #23_
25. LSP formatting — Medium (~2–4 d)
26. Enforce the module API at call sites — Medium (~2–4 d) — [T-049] — _after [T-007] and [T-031] item 5_
27. Additional stdlib functions — Medium (~3–5 d)
28. Arena/region-based allocation — Medium–Large (~3–7 d)
29. ✅ ~~Runtime-error formatting in the IR (AOT/self-hosting consistency)~~ — Medium–Large (~3–7 d)
30. Remaining constant-propagation extensions — Medium–Large (~3–7 d) — _after #14, #20_
31. Narrow integer widths — Large (~1–2 w)
32. AOT materialises values in canonical little-endian — Small (~0.5–1 d) — _once AOT exists_
33. Review error reporting pipeline — Large (~1–2 w)
34. Resource types with destructors — Large (~1–2 w)
35. ✅ ~~Repeat deep silent-errors audit~~ — Medium (~2–3 d) — _after #33 (soft)
36. ✅ ~~Module-level constants: both array forms fold~~ — [T-050]
37. ✅ ~~Stale bounds-check and implementation-status documentation~~ — Small (~0.5 d) — [T-051]
38. ✅ ~~Assigning a non-optional value to an optional scalar silently clears it~~ — Small (~0.5–1 d) — [T-056] — **1.0.0 gate**
39. ✅ ~~ABI descriptor stability across compiler versions is not stated~~ — Small (~0.5 d) — [T-057]
40. ✅ ~~A write through a reference or field is reported “unused”~~ — Small (~0.5 d) — [T-058]
41. ✅ ~~Composite output formatting consistency (units in `write` vs `debug`, bare unit text, struct braces, binary placeholders)~~ — Small–Medium (~1–2 d) — [T-059] — **1.0.0 gate**

Notes on the non-obvious placements:

- **#6 after #2** — the trailing-comments change should follow the comment-representation decision to avoid rework.
- **#9 is the diagnostic only** — extending assignment targets to the full postfix chain is [T-032] row 4, which this fix does not wait for.
- **#11 and #12 come from the LDP-0003 verification pass** — both are pre-existing ownership defects found while closing the aggregate-copy cleanup; they are small and independent of the array work.
- **#15 does not wait for #33** — a dependency module's dropped diagnostics are a local pipeline defect; the wider error-reporting refactor is not a prerequisite.
- **#17 after #16** — satisfied: [T-046] is closed, so a reciprocal unit's
  observable `#unit of` check exists; the grammar addition can land on its own.
- **#18 unblocks the enum-variant half of the LDP-0003 array work** — array-typed variant fields stay gated until the payload slot can hold a descriptor; the same layout fixes the existing `text` variant payload failure.
- **#24 after #23** — rename is built on go-to-references (hard dependency).
- **#26 after [T-007] and [T-031] item 5** — enforcing the module API where a call is resolved needs the signature-keyed lookup and the `use` vs `import fn` decision.
- **#30 after #14 and #20** — `pow` folding must match integer-power semantics, and `eval_const_value` consolidation assumes `#switch` exists.
- **#35 after #33** — the audit is a _soft_ "ideally after" the error-pipeline refactor; if you'd rather run it at the next release boundary regardless, it can move up to the Medium tier.
- **#38–#40 come from the LDP-0003 review follow-up** — #38 is a 1.0.0
  gate and should be scheduled with #11/#12 despite its position; the three
  entries are appended rather than inserted so the existing cross-references in
  these notes stay valid.
- **#41 is a 1.0.0 gate** — deferred until the current LDP-0007 implementation
  work lands, then scheduled before the 1.0.0 freeze.

## Next Priority Features (ranked by impact)

### 🔴 1.0.0-Blocking: Open Items from `__lale_read_uptime`

The following items must be resolved before Lale 1.0.0.

1. **Move `__lale_timestamp` to the standard library**

   #### Status

   🔴 Not started — deferred (see `doc/proposals/LDP-0002-builtin-uptime.md` §7; the migration steps are itemised under **Work** below)

   #### Background

   `__lale_timestamp()` is the pre-existing `builtins.lale` extern that returns the current UTC wall-clock time as ISO-8601 text. The `__lale_read_uptime` work decided wall-clock time is a library concern, so `__lale_timestamp` moves to the stdlib as a `core.lale` `export fn` wrapping `clock_gettime(CLOCK_REALTIME)` plus a calendar/`strftime`-style formatter.

   #### Work
   - Reimplement ISO-8601 UTC formatting in Lale stdlib, replacing the interpreter's `system_timestamp_utc()`.
   - Keep `import fn signature __lale_timestamp()` in `builtins.lale` as the no-stdlib hook.
   - Update the compiler's logging lowering — `timestamp_expr()` and `debug_suffix_value()` in `src/ir_gen.rs` currently hardcode `__lale_timestamp`.

   #### Depends on

   The underflow-guard fix (done); otherwise independent.

2. **Make builtins `import fn` hooks user-callable in no-stdlib mode**

   #### Status

   🔴 Not started — pre-existing behaviour

   #### Background

   With `--stdlib-level none`, builtins `import fn` hooks (`__lale_malloc`, `__lale_read_uptime`, `__lale_timestamp`, …) report "Function '…' is not defined" during user semantic analysis — identical for `__lale_malloc`. The "compiles without the standard library" acceptance criterion needs this to work, or the criterion needs a different meaning.

   #### Work
   - Investigate how builtins `import fn` symbols are (or are not) registered during user analysis in no-stdlib mode.
   - Make the hooks resolvable as link-time externs for user code when the stdlib is absent.

   #### Depends on

   None — independent of the stdlib.

3. **Manually verify the `__lale_read_uptime` acceptance criteria that unit tests cannot cover**

   #### Status

   🔴 Not started — manual verification required

   #### Background

   Three acceptance criteria from `doc/proposals/LDP-0002-builtin-uptime.md` §10 cannot be exercised by unit tests on a development host and must be verified manually before 1.0.0:

   - **Never constant-folded, CSE'd, or reordered** — inspect the generated IR to confirm two `__lale_read_uptime()` calls emit two separate `@__lale_read_uptime` calls (not one merged/folded value).
   - **Includes suspend time where the platform can measure it** — verify on a real target (Linux `CLOCK_BOOTTIME` across suspend/resume, or a bare-metal always-on counter) that sleep time is counted.
   - **Compiles without the standard library** — confirm the compiler type-checks the `import fn` hook with `--stdlib-level none`, or that the criterion is met in its clarified sense.

   #### Depends on

   Item 2 (user-callable builtins) for the third sub-point.

4. **Fixed-length (6-decimal) formatting for the logger's uptime column**

   #### Status

   🔴 Not started — blocked on [T-002]

   #### Background

   The `<uptime s>` column of `log`/`warn`/`alert` renders the absolute uptime as an `f64` seconds value using the shortest round-trip formatter (Ryu), so it prints `1360950.431128583` with a variable number of decimals. The settled design is to render it with a **fixed six decimal places** (microsecond precision) once user-specified numeric formatting ([T-002]) exists.

   #### Work
   - Implement [T-002] (fixed decimal places).
   - Point the logger's absolute-uptime column at the fixed-6-decimal formatter instead of the shortest round-trip formatter (`generate_leveled_output` in `src/ir_gen.rs`).

   #### Depends on

   [T-002] (user-specified numeric formatting).

### 🟠 High Priority: Features

1. **[T-001] Additional stdlib functions**

   #### Status

   🔴 Not started

   - Includes: math functions, string manipulation, parse functions (`parse_float`, `parse_int`,
     `parse_uint`) to complement the `read` statement redesign.

   #### Effort

   Medium (~3–5 days) — many functions, but mostly thin FFI wrappers or small pure-Lale utilities; the parse functions already exist.

   #### Depends on

   None — the stdlib FFI infrastructure already exists. `abs` [T-006] is a math function that could be folded in here.

2. **[T-002] User-specified numeric formatting**

   #### Status

   ✅ Implemented by LDP-0014 (output formatting). The `format` clause, `as text`
   conversion, and interpreter/runtime formatting contract are in place. The
   remaining T-002 work is the AOT backend and parity verification; the logger's
   fixed-6-decimal uptime column can now use `places 6`.

   #### Background

   The default float formatting follows the mainstream convention: shortest round-trip (Ryu, via the `ryu` crate), plain decimal for human magnitudes, scientific notation for extremes, and trailing zeros stripped (implemented in `src/interpreter.rs`, `call_extern`). Users still need explicit control over precision, padding, and notation for reporting and data export.

   #### Design question

   Lale already uses `{expr}` for string embedding. Candidates for the formatting syntax:

   - `printf`-style suffix: `{E_k:2f}`, `{E_k:e}`
   - Named specifier: `{E_k to 2 places}`, `{E_k as scientific}`
   - A `format` function: `format(E_k, "0.00")`

   The choice must respect Lale's "almost no punctuation" stance and the "built-in, not bolted-on" principle.

   #### Requirements
   - Fixed decimal places, significant digits, scientific/plain notation, padding
   - Works in string embedding and standalone conversion
   - Consistent between interpreter and future AOT backends

   #### Effort

   Medium (~2–4 days) — a design decision plus a format-spec parser and stdlib functions.

   #### Depends on

   None directly. Builds on the shortest round-trip float formatting in `src/interpreter.rs` (`call_extern`); a `format`-function approach overlaps Additional stdlib functions [T-001].

3. **[T-003] Narrow integer widths are not enforced in the main memory model**

#### Status

🔴 Not started — pre-existing correctness gap

#### Problem

The interpreter's SSA registers hold integers as `Value::Int(i64)` /
`Value::Uint(u64)` regardless of declared width. The main `Store`/`Load`
instructions use the field-based `MemoryManager`, which does not truncate
to `i8`/`i16`/`i32`.

Result: under `--unchecked-overflow`, `127 as i8 + 1` prints `128` instead
of wrapping to `-128`. The addition wraps at 64 bits in the register and is
never truncated at the declared width.

#### Fix

Make the main data path width-aware: teach `MemoryManager::store`/`load` to
truncate/sign-extend using the value's declared `IrType`. This touches the
core memory representation and should be a dedicated pass.

#### Tests

- `i8`/`i16`/`i32` wrap boundaries under `--unchecked-overflow`.
- Global and function-local narrow variables.
- Struct fields and array elements of narrow integer type.

#### Effort

Large (~1–2 weeks) — touches the core `Store`/`Load` memory representation and needs a dedicated pass.

#### Depends on

None required — standalone via teaching `MemoryManager` to truncate.

4. **[T-004] Euclidean remainder for negative operands** ✅ Resolved

   #### Status

   ✅ Resolved — `%` now returns the Euclidean remainder (always non-negative), matching mathematical convention.

   #### Done
   - Interpreter `Rem` handler uses `rem_euclid` for signed operands (`src/interpreter.rs`).
   - Const-eval `fold_signed_binary` uses `rem_euclid` (`src/semantic_analysis/const_eval.rs`).
   - Documented in `doc/lale.md` (Operators) and `doc/ARCHITECTURE.md` (§4.5.7a).
   - Tests: const-eval unit test `signed_rem_is_euclidean` and integration test `test_remainder_is_euclidean` cover `-5 % 3 == 1`, `5 % -3 == 2`, `5 % 3 == 2`, `-5 % -3 == 1`.

5. **[T-005] Integer `^` stores a float value under an integer result type** ✅ Resolved

#### Status

✅ Resolved (August 2026) — integer bases use integer exponentiation

#### Done

- Added the `CheckedPow` IR instruction (checked integer exponentiation by
  squaring) with printer/parser/verifier support; `Pow` on integer operands now
  performs wrapping exponentiation instead of producing a float bit pattern.
- IR generation selects `CheckedPow` for integer result types when overflow
  checking is on and `Pow` otherwise; floating-point bases keep `Pow`.
- The interpreter traps on a negative exponent for an integer base and on
  overflow (unless `--unchecked-overflow`).
- Constant evaluation folds integer `^` (`fold_integer_pow`), so a module-level
  `var p as i32 = 2 ^ 3` now folds to `8`; constant overflow is reported by
  `check_integer_overflow`.
- Tests in `tests/runtime/overflow_tests.rs` and
  `tests/runtime/static_folding_tests.rs`.

#### Problem

`^` is exponentiation (not XOR). IR generation emits `Pow` with the **integer
result type**, while the interpreter converts both operands to `f64` and
produces a `Float`. An integer-typed power therefore stores the
floating-point bit pattern: `var p as i32 = 2 ^ 3` reads back as `1090519040`,
not `8`. The declared type and the runtime value disagree, so the result is not
merely imprecise — it is unrelated to the operands. A floating-point base is
unaffected (`2.0 ^ 3.0` is `8`).

This also blocks integer `^` in a module-level constant initialiser
(LDP-0003 §2.1.6): folding it would bake the wrong value, so the gate keeps
rejecting it. Once the result type is fixed, the folder can admit it.

#### Fix

Two coherent options; they differ in language surface, not in effort:

1. **Integer result for an integer base** (recommended). Add an integer power
   path (checked exponentiation by squaring, `O(log n)`), trap on a negative
   exponent for an integer base, and keep `Pow` for floating-point operands.
   Then `2 ^ 3` is `8`, and integer `^` becomes foldable.
2. **Floating-point only.** Reject an integer base for `^` at semantic
   analysis. Cheaper, but removes integer exponentiation from the language.

#### Tests

- `2 ^ 3` in an `i32` context has value `8` (not `8.0`, not `1090519040`).
- `2 ^ -1` traps for an integer base.
- `2 ^ 3` in an `f64` context still yields `8`.
- A module-level `var p as i32 = 2 ^ 3` folds to `8` once the result type is
  fixed (the gate's admission then follows the folder).

#### Effort

Small–Medium (~1–2 days) — integer fast path for `Pow` plus a negative-exponent
trap across IR, interpreter, and const-eval.

#### Depends on

None required. The const-eval `pow` fold ([T-019]) should mirror whichever
option is chosen; option 1 also unblocks the integer-`^` initialiser.

6. **[T-006] `abs` of a signed minimum must trap or widen** ✅ Resolved

#### Status

✅ Resolved (August 2026) — built-in `abs` traps on a signed minimum

#### Done

- Added the built-in `abs(x)` call for one numeric scalar (`i8`–`i64`,
  `u8`–`u64`, `f16`–`f64`); it preserves the argument's type and unit, and a
  user-defined or imported `abs` shadows it.
- Added the `Abs` IR instruction (printer/parser/verifier/round-trip coverage)
  and interpreter support: a signed integer minimum traps, unsigned values pass
  through, and a float has its sign cleared. The signed-minimum trap is
  unconditional — `--unchecked-overflow` does not wrap it to a negative value.
- Constant-folded the built-in `abs` in both the semantic analyzer and the IR
  generator (`const_eval::fold_abs`), so a constant `abs` can seed module-level
  constants and `abs` of a constant signed minimum is a compile-time error
  (`tests/ir/compile_time_integer_overflow_tests.rs`, `tests/runtime/overflow_tests.rs`).
- Documented in `doc/lale.md`, `doc/ARCHITECTURE.md` §4.5.10, and
  `doc/IR_SPECIFICATION.md`.
- Tests in `tests/runtime/overflow_tests.rs` (`abs` values, `i8`/`i64` minimum
  traps, unchecked still traps) and `tests/types/expr_unit_tests.rs` (unit/type
  preservation, non-numeric argument, arity).

#### Problem

In two's complement, `abs(i8::MIN)`/`abs(i64::MIN)` cannot be represented in
the same type (max is one less than `-MIN`). Returning a negative value is a
mathematical disaster.

#### Fix

Trap on `abs` of a signed minimum, or return a wider type. Never return a
negative value.

#### Tests

- `abs(i8::MIN)` and `abs(i64::MIN)` trap (or widen correctly).

#### Effort

Small (~0.5–1 day) — add an `abs` builtin that traps (or widens) on a signed minimum.

#### Depends on

None. Overlaps Additional stdlib functions [T-001].

7. **[T-007] Function overloading — full-signature identity and mangling** ✅ Resolved

   #### Status

   ✅ Resolved (August 2026) — tracked in `roadmap.md` §3.2 item 2

   #### Done
   - `QualifiedFunctionName::from_signature` mangles the full signature
     (simple name + sanitized parameter types + canonical normalized units);
     equivalent unit spellings share one name.
   - Removed the conflicting `functions` `UNIQUE (module_path, simple_name,
return_type)` constraint; duplicate full signatures are an explicit
     `Function '…' with signature '…' is already defined` error.
   - `fn_info_cache` is keyed by the full-signature name; `lookup_function*`
     accepts the qualified name (and falls back to the simple name) and reads
     parameters/units from the database. `FnScopeKey` carries `param_units` so
     locals of unit-differing overloads have distinct scopes.
   - Added overload resolution (`SqliteSymbolManager::resolve_function`): one
     candidate keeps the previous single-function path; multiple candidates are
     scored by argument types and units (exact > compatible > literal/numeric
     conversion), with ambiguity and no-match diagnostics. Semantic analysis
     records the chosen full-signature name per call site; IR generation reads
     it back and uses `find_qualified_function_by_args` as the fallback.
   - `import fn` C externs stay plain, unmangled names and cannot be overloaded;
     `export C fn` keeps its plain name.
   - Tests: `tests/declarations/function_overloading_tests.rs`, the
     `qualified_names` mangling unit test, and the existing suite.

   #### Follow-up (not blocking)
   - Module qualification in the mangled name is not encoded yet. Same-signature
     functions in two different modules now collide at the symbol-table primary
     key and are reported as duplicate definitions instead of being silently
     overwritten. Encoding the module requires the builtins/stdlib prelude loader
     to analyze each file with its own module path (currently they are analyzed
     as one merged program), so that is a separate change.

   #### Problem

   Lale intends overloads via C-style name mangling, but the feature is not wired
   end-to-end and today silently misbehaves: the mangling omits units and module
   qualification, resolution is by simple name (not signature), the arg-type
   resolver is dead code, the schema UNIQUE constraint contradicts the mangling
   scheme, and redefining a function name reports nothing.

   #### Fix
   - Make function identity a full signature (name + parameter types + units).
   - Upgrade the mangling to encode the full signature.
   - Keep `import fn` externs unmangled (plain C names, no overloading).
   - Reconcile the `functions` UNIQUE constraint.
   - Key `fn_info_cache` and every `lookup_function*` query by signature.
   - Wire `find_qualified_function_by_args` into the main call path.
   - Emit an explicit "duplicate function name" error so no definition is silently dropped.

   #### Effort

   To estimate.

   #### Depends on

   `roadmap.md` §3.2 item 1 (language semantics cleanup).

8. **[T-008] Derived SI units (scale-1 aliasing)** ✅ Resolved

   #### Status

   ✅ Resolved (August 2026) — tracked in `roadmap.md` §3.2 item 10

   #### Done
   - Added the `DERIVED_SI_UNITS` name→base-vector table in `src/types/mod.rs`.
   - `NormalizedUnit::parse_term` expands recognized derived unit names before
     falling back to a base unit; display stays canonical and `rad` remains a
     distinct angle dimension (`sr → rad²`).
   - Unit tests cover the table and the non-aliased units; semantic tests in
     `tests/types/expr_unit_tests.rs` cover `J ≡ kg⋅m²/s² ≡ N⋅m`, `W ≡ V⋅A`,
     `Hz ≡ s⁻¹`, `sr ≡ rad²`, `rad` distinctness, and rejection of `L`, `°C`,
     `eV`, `deg`, `arcmin`.
   - Documented in `doc/lale.md` and `doc/ARCHITECTURE.md` §4.5.6.

   #### Problem

   Named SI derived units (`J`, `N`, `Hz`, …) should normalize to their base-unit
   decomposition so the analyzer treats `J`, `kg⋅m²/s²`, and `N⋅m` as the same
   quantity. Display stays canonical (no auto-shortening), and `rad` remains a
   distinct angle dimension.

   #### Fix
   - Add a `DERIVED_UNITS` lookup (name → base-vector) in `src/types/mod.rs`.
   - Expand recognized named units during `NormalizedUnit::parse`.
   - Keep `format_unit` canonical.
   - Keep `rad` distinct and alias `sr → rad²`.
   - Test `J ≡ kg⋅m²/s² ≡ N⋅m`, `W ≡ V⋅A`, `Hz ≡ s⁻¹`, `sr ≡ rad²`, and that `L`,
     `°C`, `eV`, `deg`, `arcmin` are NOT aliased.

   #### Effort

   Done.

   #### Depends on

   `roadmap.md` §3.2 item 1 (language semantics cleanup).

9. **[T-009] Matrix operations — retired (matrices are rank-2 arrays)**

   #### Status

   ⚫ Retired — superseded by LDP-0003 §3.7 (dynamic arrays and views)

   #### Decision

   No `matN` / `matNxM` type family is planned. A **rank-2 rectangular array** is the
   matrix representation, and the vector/matrix operations are defined on array operands:

   | Operation            | Array form                                              |
   | -------------------- | ------------------------------------------------------- |
   | matrix × matrix      | `m * n`, inner extents checked                          |
   | matrix × vector      | `m * v`                                                 |
   | transpose            | `transpose(m)`                                          |
   | determinant          | `determinant(m)` — square, floating-point elements      |
   | inverse              | `inverse(m)` — optional result, `nothing` when singular |
   | element-wise `+`/`-` | `a + b`, identical shapes                               |
   | scalar `*`           | `s * a` / `a * s`                                       |

   #### What the old design would have added that is not there now
   - A compile-time element count in the type (`mat3` is a 9-element value). Arrays make
     the count a **value** (LDP-0003 §2.1.10), checked statically where it is known and at
     run time otherwise.
   - Per-element units are still not expressible (units attach to the whole value), exactly
     as the old entry already noted.

   #### Depends on

   Nothing — implemented with the LDP-0003 vector/matrix migration.

### 🟡 Medium Priority: Blocking Future Work

1. **[T-010] Interpreter-only handlers bypass IR — block AOT consistency**

   #### Status

   🟡 In progress — 7 of 9 handlers resolved (see Resolution below). V3 memory migration: complete. All allocations on real heap via `AllocLog`. `MemoryManager` serves as typed‑value cache with regions at every address. No dual‑mode reads, no `unsafe` fallbacks. FFI reads raw bytes directly.

   #### Source

   `src/interpreter.rs` — `FuncRef::External` handlers in `execute_instruction_with_memory`

   #### Audit date

   August 2026

   #### Resolution (Aug 2026)

   | Handler                           | Status                 | Resolution                                                                                                                                           |
   | --------------------------------- | ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `text` constructor                | ✅ Removed             | Dead code — `generate_fn_call_expr` short-circuits to `BuildStruct` IR instruction                                                                   |
   | `ptr_difference`                  | ✅ Moved to IR         | New `Instruction::PtrDiff` + `IrBuilder::ptr_diff()` replaces `call_named`                                                                           |
   | `__lale_pow_f64_f64`              | ✅ Replaced            | Removed handler; added `pow` extern (thin f64::powf wrapper)                                                                                         |
   | `__lale_write_stdout_pointer_i64` | ✅ Merged into `write` | All 4 I/O handlers removed — calls now go through `write(fd, ptr, len)` extern (fd=1 stdout, fd=2 stderr). `lale_put_str_impl` (~110 lines) deleted. |
   | `__lale_write_stderr_pointer_i64` | ✅ Merged into `write` | (same)                                                                                                                                               |
   | `__lale_error_pointer_i64`        | ✅ Merged into `write` | Error output now calls `write(2, ptr, len)`                                                                                                          |
   | `__lale_alert_pointer_i64`        | ✅ Merged into `write` | Alert output now calls `write(2, ptr, len)`                                                                                                          |

   ##### Remaining

   (2 items):

   | Item                            | Description                                                                                                                                                                                                                                                                       |
   | ------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
   | `__lale_read_line`              | ✅ Deferred (same as strto\*). `TODO(AOT)` comment added. Stdin fd=0 support in `read` extern is done. Full stdlib implementation would require byte‑by‑byte reads + dynamic buffer growth — not practical in pure Lale today. When AOT exists, call libc getline/fgets directly. |
   | `strtod` / `strtol` / `strtoul` | ✅ Deferred. `TODO(AOT)` comment added. Thin FFI wrappers — AOT would call libc directly.                                                                                                                                                                                         |

   #### Already Resolved

   (moved to builtins.lale IR):

   | Handler                                               | Resolution                                                                                                                                     |
   | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
   | `__lale_f64_to_str_f64`                               | Re-added Sept 2026 — shortest round-trip (Ryu) needs 128-bit arithmetic Lale cannot express; implemented in `src/interpreter.rs` `call_extern` |
   | `__lale_i32_to_str` / `i64` / `u64` / `bool` / `char` | Removed July 2026 — moved to builtins.lale                                                                                                     |

   #### Platform Abstractions

   (same semantics in interpreter and AOT):
   `puts`, `__lale_exit`, `__lale_malloc_u64`/`malloc`, `__lale_free_pointer`/`free`,
   `open`, `read`, `write`, `close`. These wrap libc/POSIX with identical behavior across backends.
   The interpreter emulates the POSIX interface; AOT links against real libc — same result.

   ##### Will Crash

   (unimplemented):
   void-call catch-all (line 2896).

   `fread` is no longer part of the boundary — the buffered stdio family
   (`fopen`/`fread`/`fwrite`/`fclose`/`fseek`) is dropped by the single low-level
   FFI decision; buffered I/O is built in Lale. See `doc/ABI_SPECIFICATION.md` §4.

   ##### Impact

   The 2 remaining items are deferred until AOT: `__lale_read_line` (complex to
   implement in pure Lale — byte‑by‑byte reads, dynamic buffer growth), and
   `strtod`/`strtol`/`strtoul` (thin FFI wrappers). Both have `TODO(AOT)`
   comments. The `read` extern already supports fd=0 (stdin) — enough groundwork
   for AOT.

   ##### Resolution Order

   No further action for interpreter. When AOT exists: link all three against libc (getline, strto\*).

   #### Effort

   None remaining in the interpreter; `__lale_read_line` and `strtod`/`strtol`/`strtoul` are deferred to AOT.

   #### Depends on

   None — foundational.

2. **[T-011] Symbol table oddities** ✅ Resolved

   #### Status

   ✅ Resolved — 5 issues resolved; the FK issue found during UTF-8 Phase 1 is fixed.

   #### Issues Resolved
   1. `text` now shows as `TypeDef` instead of `Function` with `→ __lale_type_def` sentinel. Added `SymbolKind::TypeDef` variant to properly separate type definitions from functions. Removed the `__lale_type_def` sentinel hack.
   2. Parameters already correctly distinguished from variables (confirmed as pre-existing fix — `is_parameter` column and `SymbolKind::Parameter` are used).
   3. `lookup_type()` now properly queries and returns `start_pos`/`end_pos` from the `type_defs` table instead of hardcoding zeros. Added `start_pos`/`end_pos` columns to the `type_defs` CREATE TABLE.
   4. Schema normalization reviewed — the `variables` table's denormalization (storing globals, locals, and parameters together) is acceptable technical debt for query simplicity.

   #### Remaining
   - **`define_type_with_fields` `INSERT OR REPLACE` broke the `type_defs` → `type_def_fields` foreign key.** Re-registering a type (e.g. `text`, pre-registered in Rust and again in `builtins.lale`) deleted the `type_defs` row while `type_def_fields` still referenced it, causing `lookup_type("text")` to intermittently return `None`. Fixed: `define_type_with_fields` now updates the existing `type_defs` row (`UPDATE`, else `INSERT`), deletes the previous `type_def_fields` rows explicitly, and inserts the new fields in order — no `INSERT OR REPLACE`, no upsert, and no `ON DELETE CASCADE`, matching LDP-0010's principle (§2.1, R2). The `text`/`binary` type/unit resolution special-cases are no longer needed and were removed.

   #### Effort

   Done — explicit child-row replacement plus a regression test for re-registering a type with fields.

   #### Depends on

   None — a self-contained SQLite fix. The LSP cross-file features [T-013] build on the same symbol table, but aren't blocked by this FK fix.

3. **[T-012] Runtime-error formatting is interpreter-only (not in the IR) — AOT/self-hosting consistency** ✅ Resolved

   #### Status

   ✅ Resolved — the trap message now lives in the IR as a color-free render spec; color is applied at the output boundary and controlled by `--color`.

   #### Done
   - Trap instructions (`BoundsCheck`, `ZeroCheck`, `CheckedAdd`/`CheckedSub`/`CheckedMul`/`CheckedNeg`, `UnwrapOptional`) carry an ordered `Vec<RenderPart>` of literal-text and value operands, concatenated with "operands render as decimal" (`src/ir/instructions.rs`, `src/ir/builder.rs`).
   - The IR spec is color-free. The interpreter renders it and wraps it in ANSI color plus a trailing newline at the output boundary (`render_parts_and_abort` / `reject_non_finite` in `src/interpreter.rs`).
   - Added `--color=auto|always|never` (default `auto`, TTY-detected); the legacy `--no-color` flag is preserved and forces `never` (`src/main.rs`, `src/config/mod.rs`).
   - Golden tests assert byte-identical output for bounds, checked-overflow, `NaN`, and infinity traps (`tests/runtime_error_format_tests.rs`).

4. **[T-014] Canonical little-endian must be enforced when values are materialised in memory**

   #### Status

   🟢 Not started — latent until an AOT backend writes values to memory

   #### Source

   `doc/ABI_SPECIFICATION.md` §2 ("Endianness: little-endian") and the future AOT
   backend.

   #### Severity

   Low today — no multi-byte value is materialised as bytes yet. Binding on AOT
   from the start.

   #### Problem

   The ABI fixes little-endian, but nothing currently writes a multi-byte number
   into memory as bytes: the interpreter keeps values as typed `Value`s in
   `MemoryManager` regions, and its only real-heap writes are byte copies of
   text/binary payloads. An AOT backend will emit stores, and those stores must
   produce the canonical byte order rather than the host's, or a little-endian
   Lale program would behave differently on a big-endian target.

   The former interpreter helpers `v3_store`/`v3_load`, which an earlier version
   of this item referenced, had no callers and have been deleted.

   #### Fix

   Emit explicit little-endian stores in the AOT backend (or byte-swap on a
   big-endian target), and add an ABI conformance test asserting the byte order
   of a multi-byte value written to memory.

   #### Effort

   Small (~0.5–1 day) once AOT code generation exists.

   #### Depends on

   The AOT backend. No longer depends on [T-010]: the interpreter has no
   raw-byte path.

### 🟡 Control Flow Simplification (from proposal.md) — ✅ Implemented August 2026

Based on `doc/proposal.md` (2026-08-04). All phases implemented. Only tests remain.

#### Phase A — New Statements

- [x] **A1. Grammar**: `when_stmt`, `move_on_stmt`, `missing_code_stmt` rules in `lale.pest`
- [x] **A2. AST Builder**: `build_when`, `build_move_on`, `build_missing_code` in `builder.rs`
- [x] **A3. AST Definitions**: `WhenStmt`, `MoveOnStmt`, `MissingCodeStmt` in `definitions.rs`
- [x] **A4. Semantic Analysis**: `visit_when`, `visit_move_on`, `visit_missing_code` in `analyzer.rs`.
      `missing code` emits compile error in release mode.
- [x] **A5. IR Generation**: `generate_when` (condbr), `MoveOnStmt` (no-op),
      `generate_missing_code_warning` (runtime warning in debug) in `ir_gen.rs`
- [x] **A6. Interpreter**: Uses existing condbr/move-on/missing-code as no-ops.
- [x] **A7. Tests**: `when` with true/false, `move on` in `if`/`else` branches,
      `missing code` debug vs release.

#### Phase B — Rename and Upgrade

- [x] **B1. Grammar**: `match_stmt` with `when` arms + `else`, `switch_stmt` with
      `case` + `default`, `SwitchPattern` enum in `lale.pest`
- [x] **B2. AST Builder**: `build_match`, `build_switch`, `build_switch_case`,
      `build_switch_pattern`, `build_match_arm` in `builder.rs`
- [x] **B3. AST Definitions**: `MatchStmt` (+`MatchArm`), `SwitchStmt` (+`SwitchCase`,
      `SwitchPattern`) in `definitions.rs`. Old `BranchStmt` removed.
- [x] **B4. Semantic Analysis**: `visit_switch` with exhaustiveness checking for
      enums, `visit_match` in `analyzer.rs`
- [x] **B5. IR Generation**: `generate_switch` (discriminant + IfElse chain),
      `generate_match` (ordered condbr chain) in `ir_gen.rs`
- [x] **B6. Tests**: `match` with 3+ `when` arms, `switch` on enum (all variants
      covered), `switch` on string with `default`, exhaustiveness errors.

#### Documentation

- [x] Proposal (`doc/proposal.md`)
- [x] User guide (`doc/lale.md` § Control Flow)
- [x] Architecture (`doc/ARCHITECTURE.md` § 4.3, § 5.24)
- [x] Editor syntax (Zed + VS Code + LSP)

#### Compile-Time Counterparts — ⚠️ Not Yet Implemented

The runtime-only constructs were renamed/added but their compile-time (`#`-prefixed)
counterparts were not. Currently only `#if` / `#else if` / `#else` / `#end if`
exist (`CtIfStmt`). Missing:

- [ ] `#when` — compile-time one-sided guard
- [ ] `#match` / `#when` — compile-time ordered condition chain
- [ ] `#switch` / `#case` — compile-time value dispatch

#### Effort

Medium (~2–4 days) — three new compile-time statements spanning grammar, AST, semantic analysis, and IR.

#### Depends on

None — the runtime counterparts already exist. Overlaps the `#switch` evaluator consolidation in [T-019].

### 🟡 Programmer Silent Errors — from `doc/Lale Programmer Silent Errors.md`

The following are potential solutions for silent errors a Lale programmer can
write that compile and run without complaint but produce wrong results.
See [Lale Programmer Silent Errors](Lale%20Programmer%20Silent%20Errors.md) for the full analysis.

- [ ] **Consider named arguments for type constructors** — same-typed field swaps could be prevented by allowing `Rect(width = w, height = h)` syntax. This would make order irrelevant when names are provided, while still allowing positional syntax for brevity when order is obvious. — Effort: Medium (~2–4 days). — Depends on: none.
- [x] **Implement integer overflow detection** — ✅ Resolved. Constant `+`/`-`/`*`/`⋅` overflow/underflow (signed and unsigned) is rejected at compile time via `check_integer_overflow`; non-constant operands trap at runtime via `CheckedAdd`/`CheckedSub`/`CheckedMul`/`CheckedNeg`. `--unchecked-overflow` disables both.
- [ ] **Consider `pointer to` behind `unsafe`** — pointer arithmetic out of bounds is currently a footgun. Making `pointer to` require `unsafe` would be a language-level acknowledgment of the risk, but would also make legitimate pointer usage more verbose. — Effort: Small–Medium (~1–2 days). — Depends on: none.
- [x] **Implement memory management** — ✅ Resolved (August 2026). `allocate`/`release` keywords and `on exit` provide explicit heap control. The compiler manages `text` allocations automatically.

  #### Problem 1: `text` — Language-Created Allocations

  ✅ Resolved (August 2026)

  String embedding (`"x = {x}"`), type-to-string conversions, and concatenation all allocate behind the scenes. The compiler manages `text` allocations automatically — the user never writes `release` for a string.

  - [x] **`text` auto-free at scope exit** — compiler tracks `text`-typed locals and frees heap data at scope exit. Parameters, returned values, and globals are skipped (ownership transfers).
  - [x] **Inline `text` free in output statements** — `write`/`warn`/`debug`/`alert` free string data after output. `heap_dealloc` is idempotent — double-free from auto-free is harmless.
  - [x] **Builtins allocate exact-size buffers** — `u64_to_str`, `i64_to_str`, `char_to_str`, `f64_to_str` return `text` directly without double allocation.
  - [x] **Leak detector with source tracking** — `MemoryManager` tracks `heap_alloc`/`heap_dealloc` and reports leaked allocations with file/line/column at program exit in debug builds. Every test run is a leak test.
  - [x] **Static global string data** — global `text` data is allocated via `alloc_static_string` (static address pool, not `AllocLog`) and lives for the program's lifetime, matching an AOT backend's `.rodata`/`.data`. It is intentionally never reported as a leak.
  - [x] **Enum helper `Ptr(text)` return leaks** — ✅ Fixed. Enum display/name helpers now return `text` by value (not `Ptr(text)`), and nested `text` fields (including enum variant payloads) are reclaimed via value-based recursion in `collect_str_allocas`.

  #### Problem 2: Raw Pointers — User-Initiated Allocations

  ✅ Resolved (August 2026)

  `allocate` and `release` are now first-class language keywords. `on exit` provides Zig-style deferred cleanup at scope exit. The programmer controls all raw pointer allocations — the compiler provides the tools.

  - [x] **`allocate`/`release` keywords** — first-class language constructs for heap memory allocation and deallocation (`var buf as pointer = allocate 1024; release buf`).
  - [x] **`on exit` statement** — `on exit release buf` defers execution to scope exit. Compile-time expansion (like Zig's `defer`), zero runtime overhead.
  - [x] **Compile-time `allocate`/`release` pairing lint** — implemented in the semantic analyzer (`doc/ARCHITECTURE.md` §4.5.7b): warns on unreleased allocations, overwritten allocations, double release, and use-after-release in functions and test cases, with branch-joined tracking. — Effort: Small (~1 day).
  - [ ] **Consider arena/region-based allocation** — `arena` blocks for batch-allocate/batch-free patterns. Follow-up optimization. — Effort: Medium–Large (~3–7 days). — Depends on: none; alternative follow-up to the existing allocate/release + on exit model.
  - [ ] **Consider resource types with destructors** — `type ... drop`. Only revisit if `on exit` boilerplate or future heap-allocating types justify it. — Effort: Large (~1–2 weeks). — Depends on: none; alternative to `on exit` and the arena idea above.

### 🟢 Low Priority

1. **[T-013] LSP server — remaining features**

   #### Status

   🟡 Partial

   #### Source

   `lale-lsp/src/server.rs`

   #### Done

   diagnostics, completion, hover, semantic tokens, document symbols, go-to-definition (same-file), syntax highlighting for Zed and VS Code, keyword list (test suite, test case)

   #### Effort

   Mixed, by remaining feature:
   - go-to-definition (cross-file) — Medium (~2–4 days)
   - go-to-references — Medium (~2–4 days)
   - rename symbol — Medium (~2–3 days)
   - code actions — Small (~1–2 days)
   - formatting — Medium (~2–4 days)

   #### Depends on

   None outside the LSP. Internally: go-to-definition (cross-file) and go-to-references both need cross-file symbol-table integration; rename depends directly on go-to-references; code actions and formatting are independent.

   #### Go to Definition — Cross-File

Same-file works (AST walk of var/fn/type/enum/loop vars). Cross-file (e.g., jumping to stdlib definitions) needs symbol table integration.

#### Go to References

Not registered — needs full symbol usage tracking across files

#### Rename Symbol

Not registered — depends on references implementation

#### Code Actions

Not registered

- could suggest `as` conversions for type mismatches
- could help entering sub and superscript characters with some sort of escape sequenses

#### Formatting

Not registered — basic indentation and spacing rules

### 📐 Code Quality

1. **[T-015] Review error reporting pipeline — AST build errors block semantic analysis**

   #### Source

   `src/main.rs:compile_and_execute`, `src/ast/expr_parser.rs:build_number_literal`

   #### Severity

   Medium — affects developer experience but not correctness

   #### Problem

   The compilation pipeline has three sequential error stages: (1) grammar parsing, (2) AST construction, (3) semantic analysis. Grammar errors accumulate (pest continues past errors). Semantic errors accumulate (analyzer collects all). But AST construction fails on the first error and exits immediately, preventing semantic analysis from ever running. For example, a literal-overflow error in an AST node blocks detection of a duplicate-variable error on an earlier line.

   #### Root Cause

   `build_program()` returns `Result<Program, String>` — a single error string, not a collection. The pipeline uses `?` which short-circuits. Unlike grammar errors (which pest continues past) and semantic errors (which the analyzer accumulates in a `Vec`), AST build errors cause an immediate pipeline abort.

   #### Proposed fix

   Refactor `build_program` (and all `build_*` functions) to collect errors into a `Vec<String>` while building as much of the AST as possible. Return a partial `Program` along with errors. Then `compile_and_execute` can report all AST errors AND continue to semantic analysis. This is a significant refactor (~50+ build functions).

   #### Interim Mitigation

   Keep the `build_number_literal` error format (file:line:col) consistent with grammar/semantic error formats for visual consistency. The error is displayed in black via Rust's default `Error` display — not ideal but functional.

   #### Effort

   Large (~1–2 weeks) — refactor ~50+ `build_*` functions to accumulate errors.

   #### Depends on

   None.

2. **[T-016] Support multiple trailing comments** (`AttachedComments.trailing` `Option` → `Vec`)

   #### Status

   ✅ Done — `AttachedComments.trailing` is now `Vec<AttachedComment>`.

   #### Problem

   `AttachedComments.trailing` is a single `Option<AttachedComment>`. That is
   enough for one inline trailing comment per statement, but it cannot represent
   multiple trailing comments. Standalone comments are already preserved as
   first-class nodes; multiple _trailing_ comments are the remaining gap.

   #### Resolution

   Changed `trailing` to `Vec<AttachedComment>`, updated `extract_comments` to
   collect every trailing comment in source order, and updated the printer,
   `build_fn_call`, and consumers. Covered by
   `multiple_trailing_comments_preserve_source_order` in
   `tests/parser/comment_attachment_tests.rs`.

   #### Effort

   Small (~0.5–1 day) — mechanical type change plus call-site updates.

   #### Depends on

   None strictly, but should follow the comment-representation decision [T-017] to avoid rework.

3. **[T-017] Decide on one comment representation (attached vs. first-class)** ✅ Resolved

   #### Status

   ✅ Resolved — keep both representations; "adjacent" is now precisely defined and enforced.

   #### Decision

   Keep both (Option 1): attached metadata for adjacent comments, first-class nodes for standalone comments. "Adjacent" means:

   - `leading` = comment/doc lines directly above the statement (no blank line).
   - `trailing` = a comment on the same line, after the statement.
   - A comment on a new line _after_ the statement (after its line feed / semicolon) is standalone, even with no blank line.

   #### Done
   - Documented the model and the exact "adjacent" rule in `doc/ARCHITECTURE.md` §4.3.
   - Fixed the grammar so a leading comment before the _first_ top-level statement attaches as `leading` (the `program` rule's leading `os_ln` no longer swallows it) — `src/grammar/lale.pest`.
   - Added `tests/comment_attachment_tests.rs` covering leading, trailing, and standalone placement (including multiple leading comments and `///` docs).

4. **[T-018] Repeat the deep silent-errors audit (current for 0.3.1)**

   #### Status

   ✅ Done (2026-12-28) — audited for 0.3.1; all findings fixed

   #### Source

   `doc/silent_errors_audit.md` (version 0.3.1, audit date 2026-12-28) matches
   `Cargo.toml` (`version = "0.3.1"`)

   #### Problem

   The text-scanner in `lale-validate` (currently **0 HIGH / 1 MEDIUM / 147 LOW**)
   catches syntactic patterns, but the _manual_ deep audit in
   `doc/silent_errors_audit.md` catches what the scanner misses: empty `catch`
   blocks, `unwrap_or_default`, bare `return` without `add_error()`, and semantic
   match-arm fall-through. The audit was refreshed for version 0.3.1 (audit date
   2026-12-28); its header records the audited version, and its deep-audit rows
   report **0 HIGH / 0 MEDIUM / 0 LOW** after fixes. The single remaining scanner
   MEDIUM is the warning printer in `src/main.rs:868` (not a fallback). The
   v0.2.0 count discrepancy was reconciled in this pass.

   #### When to do it

   Per `AGENTS.md` §"Deep Audit Reminder on Version Change", a version bump is the
   right cadence — not every commit. At the next release boundary, re-run the
   full manual audit, update `doc/silent_errors_audit.md`, and check that its
   header version matches `Cargo.toml` so drift is detectable automatically.

   #### Cross-reference
   - `AGENTS.md` — "Silent Error Tracking" § Rule 2
   - `src/bin/validate.rs` — the text-scanner whose blind spots the audit covers
   - `doc/silent_errors_audit.md` — the audit report to refresh

   #### Effort

   Medium (~2–3 days) — a manual review pass over the fallback patterns, then update the audit doc.

   #### Depends on

   None. Ideally run after the error-reporting pipeline change [T-015] if that alters error paths.

5. **[T-019] Remaining constant-propagation extensions (deferred)**

   #### Status

   🟡 Deferred — additive follow-ups to the typed constant-propagation infrastructure

   Each is a scoped extension to the constant-propagation work (§4.5.7a). None is
   required for correctness today; they are tracked here so they are not lost.

   - **Deeper chain folding** — dead-branch elimination folds only the _leading_
     condition of `if`/`when`/`match`/`loop`. A later `match` arm is not eliminated
     once an earlier guard is proven `true`/`false`. (`src/ir_gen.rs`.)
   - **Aggregate constants** — the `variables` store tracks only scalars
     (`Bool`/`Int`/`Uint`/`Float`/`Text`). Structs, enums, arrays, optionals, and
     vectors are not tracked; adding them needs a recursive `ConstValue` and a
     JSON-style encoding.
   - **`f16` precision** — the fold core and interpreter treat `f16` as `f64`
     (no half-precision rounding). Proper half-precision semantics are deferred.
   - **`eval_const_value` consolidation** — the `#switch` compile-time evaluator
     (duplicated in `SemanticAnalyzer` and `OwnedAnalyzer`) overlaps with
     `expr_const_value` and has not been merged.

   Integer `^` is no longer blocked: it folds via `fold_integer_pow` after the
   runtime representation fix in [T-005].

   #### Cross-reference
   - `doc/ARCHITECTURE.md` §4.5.7a (typed folding, "Type coverage", "Still to be wired up")
   - `src/semantic_analysis/const_eval.rs` — the fold core
   - `src/semantic_analysis/analyzer.rs` — `eval_const_value`, `expr_const_value`
   - `src/ir_gen.rs` — dead-branch elimination

   #### Effort

   Medium–Large (~3–7 days) — aggregate constants (recursive `ConstValue` + encoding) is the bulk; the other three are small.

   #### Depends on

   None required. `pow` folding should match integer-power semantics [T-005]; `eval_const_value` consolidation overlaps the `#switch` evaluator (Control Flow compile-time counterparts).

6. **[T-020] Fix the dangling `doc/security/` reference**

   #### Status

   ✅ Resolved — audit written to `doc/security/README.md` (2026-09-22)

   #### Problem

   `src/lib.rs` documents "Security audits: Regular audits per
   [doc/security/](doc/security/)", but `doc/security/` did not exist in the
   repository. `AGENTS.md` ("Project Structure") also listed `doc/security/` as if
   it were present.

   #### Done

   Created `doc/security/README.md` with the initial security audit, and pointed
   the `src/lib.rs` reference at it.

   #### Effort

   Done — initial audit written; re-run at each release boundary.

7. **[T-021] Trailing comments after `add error` / `alert error messages` are not parsed**

   #### Status

   ✅ Done — grammar gap closed

   #### Problem

   Every other statement rule ends with `(info)?` (`info = { os ~ (doc | comment) }`) to
   consume an optional trailing `//` or `///` comment on the same line. Two rules in
   `src/grammar/lale.pest` omitted it: `error_push_stmt` (`add error "…"`) and
   `error_alert_stmt` (`alert error messages`). A trailing comment on those lines —
   for example `add error "x" // note` — therefore failed to parse.

   #### Resolution

   Added `statement_comments ~` and `(info)?` to both rules and updated their
   builders to extract attached comments; covered by
   `add_error_and_alert_error_accept_trailing_comments`.

   #### Workaround

   Put the comment on its own line above the statement.

   #### Effort

   Small — append `(info)?` to both rules to match the other statements.

8. **[T-022] `write` / embedded-value serialization of enum values crashes the interpreter** ✅ Resolved

   #### Status

   ✅ Resolved — the crash is gone and an embedded enum now formats as
   `Variant(args)`, the same representation `debug` uses.

   #### Resolution

   String interpolation used the `__lale_enum_name_<Enum>` helper, which prints
   the variant name only, while `debug` used `__lale_enum_fmt_<Enum>` and read the
   payload. Interpolation now calls the same `__lale_enum_fmt_<Enum>` helper
   (`src/ir_gen.rs`, the embedded-value arm of `generate_string_literal`), so
   `write "{shape}"` and `debug shape` agree, as `doc/lale.md` documents.

   Tests: `enum_tests::test_array_payload_roundtrip` and the switch-payload tests
   in `tests/control_flow/switch_tests.rs` cover `write` of a
   `Named(text)` variant; `debug` coverage already existed.

   #### Original problem

   Writing an enum value to output crashed the interpreter with an internal
   compiler error instead of serializing it. Minimal repro:

   ```lale
   enum Color Red Green end enum
   var c as Color = Red
   write c
   ```

   produced:

   ```text
   internal compiler error: GetFieldPtr: field index 1 out of bounds for struct with 1 fields
     (Rust: src/interpreter.rs:2905)
   ```

   `debug c` worked (the debug formatter reads the discriminant via
   `enum_variants`), but `write`/`stderr`/`log` and string embedded values
   (`"{c}"`) took the composite-serialization path.

   #### Root cause

   `GetFieldPtr` walked the IR `struct_def` fields of an in-register
   `Value::Struct`, and for an enum the IR layout and the runtime value disagreed
   on field count. Routing enum output through the existing formatter helper avoids
   that path entirely for enums.

9. **[T-036] Interpreter optional layout does not match the AAPCS64 ABI** ✅ Resolved

   #### Status

   ✅ Resolved — `T?` now uses the AAPCS64 packing `{ is_present: bool, value: T }`,
   not the fixed 16-byte `{ is_some @0, value @8 }`.

   #### Done
   - `Module::type_size_inner` / `type_align_inner` compute the packed layout for
     `IrType::Optional(inner)` (payload at `align_up(1, align(T))`, size rounded to
     `align(T)`); `Module::type_align` and `Module::optional_payload_offset` are
     public (`src/ir/module.rs`).
   - The interpreter's `MemoryManager::compute_type_size` and `ir_gen::ir_type_size`
     delegate optional sizing to `Module::type_size` instead of hardcoding 16.
   - `optional_payload_offset` in `src/interpreter.rs` derives the offset from
     `Module::optional_payload_offset`, so the intrinsic `Some`/`none` pair and the
     named `optional_<T>` struct agree by construction.
   - ABI conformance tests assert sizes/offsets for `i8`/`u16`/`i32`/`i64`/`bool`
     payloads and for an optional field inside a struct (`src/ir/module.rs`).
   - `doc/ABI_SPECIFICATION.md` §2 gained the concrete optional layout table and §5
     dropped the fixed-16-byte gap.

   #### Effort

   Complete.

   #### Depends on

   None directly. Related to little-endian enforcement [T-014], the other
   ABI-conformance gap.

10. **[T-039] Interpreter `Store` discards the destination type — add type-directed stores**

    #### Status

    🟢 Not started — surfaced by the LDP-0003 2b-ii rename (operator/diagnostic)

    #### Source

    `src/ir/builder.rs` (`IrBuilder::store`), `src/interpreter.rs`
    (`Instruction::Store` handler, `coerce_load_value`), `src/ir/instructions.rs`

    #### Problem

    The IR `Store` instruction carries a `ty`, but that `ty` is the **value's** type —
    `IrBuilder::store` derives it from the stored SSA value, not from the destination
    field — and the interpreter ignores `ty` on `Store` entirely. So a store whose
    value's Rust variant disagrees with the destination field's declared width is never
    checked. The load-side `int ↔ uint` normalisation that used to paper over this was
    removed (LDP-0003 2b-ii); the descriptor producers were corrected to store the
    right variant (`text`/`binary` `.bytes`/`.chars`, dynamic-array descriptor words),
    but nothing now **enforces** the invariant, so a future producer can regress
    silently.

    #### Fix
    - Give `Store` a destination type (or add `store_typed(val, ptr, dest_ty)`),
      deriving `dest_ty` from `Module::struct_layout` for struct fields and from
      `dynamic_array_descriptor_fields` for descriptor words.
    - Have codegen emit an explicit conversion to `dest_ty` (or have the interpreter
      normalise to it on store), and make the IR verifier reject a store whose value
      type is not the destination type.
    - Keep reinterpretation only where it is intentional: the
      `unsafe value at p unsafe bitcast` path, not the generic load/store.

    #### Effort

    To estimate.

    #### Depends on

    None directly. Relates to narrow-width enforcement [T-003] and the ABI layout
    conformance items [T-014] / [T-036]; it completes the LDP-0003 §4.2.16
    descriptor-field typing story.

11. **[T-040] Reassigning a `text` variable leaks its previous buffer** ✅ Resolved

    #### Status

    ✅ Resolved (2026-11-22). The replaced buffer is released before the new
    value is stored, for a literal, another variable, and an element read
    (`s = xs[1]`).

    #### Resolution

    `try_generate_assign` releases the old `text` payload before the store for a
    whole variable. A `text` held by a struct **field** was the follow-up
    [T-055] — ✅ fixed (2026-11-27): the field fallback copies a stored owning RHS
    and releases the overwritten field. A dynamic-array element's `text` is still
    copied before the release when the value aliases the array. Regression test:
    `text_reassignment_releases_the_previous_buffer`
    (`tests/runtime/dynamic_array_tests.rs`). The leak detector reports no
    `HEAP LEAK`.

    #### Source

    `src/ir_gen.rs` (text assignment) and the `text` aliasing model

    #### Problem

    Assigning a new value to a `text` variable that already holds one —
    `s = xs[1]`, or the plain scalar case `s = "a"; s = "b"` — overwrites the old
    value without releasing its buffer. This is the `text` type's own aliasing
    behaviour, not an array defect: the array is only a new way to produce a
    `text` value. It leaks one buffer per reassignment.

    #### Fix
    - Release the replaced `text` buffer before storing the new value, mirroring
      the array reassignment order (evaluate the new value, release the old, store).
    - Cover the scalar and the `s = xs[1]` cases.

    #### Effort

    Small.

    #### Depends on

    None directly.

12. **[T-041] `write` of a struct value reaches a `generate_output` ICE**

    #### Status

    ✅ Done — fixed by T-059; regression test added

    #### Resolution

    `generate_output` already has the struct rendering path from T-059; verified
    `write f()` for a struct-returning call and `write people[1]` for an array of
    structs end-to-end in
    `write_of_struct_returning_call_and_array_element`.

    #### Source

    `src/ir_gen.rs` `generate_output`

    #### Problem

    `write f()` where `f` returns a struct (and therefore `write people[1]` for an
    `array of Person`) reaches an ICE in `generate_output`; `debug` is the
    supported path and is leak-free. This predates LDP-0003 and is a general
    output limitation, not an array defect.

    #### Fix
    - Give `write` a struct rendering path (or a clear diagnostic) instead of the
      ICE.

    #### Effort

    Small–Medium.

    #### Depends on

    None directly.

13. **[T-042] Reading a `text` struct field frees it (use-after-free on the next read)**

    #### Status

    ✅ Resolved — no longer reproduces; regression tests added

    #### Resolution

    The T-040/T-054/T-055 ownership fixes already make a field read borrow the
    field's buffer and make the constructor own its parameter copy. Both repros
    now print `hello` twice without a leak; pinned by
    `repeated_text_field_reads_keep_the_buffer_owned` and
    `text_parameter_stored_in_struct_survives_callee_frame`.

    #### Source

    `src/ir_gen.rs` (member-access `text` field read and frame cleanup) and the
    `text` aliasing model

    #### Problem

    Reading a `text` field can release the field's buffer instead of leaving it
    owned by the field. `var p as P = P("hello"); write p.name; write p.name` prints `hello` and
    then NUL bytes; the first read freed the field. The same aliasing shows up
    when a `text` parameter is passed to a struct constructor: the callee's frame
    cleanup frees the parameter, so the returned struct's field is empty. Both
    reproduce with plain structs and do not involve arrays.

    #### Fix
    - Make a field read use the field's buffer without taking ownership (no
      release), matching the array element-read rule.
    - Ensure a constructor copies or moves its parameter instead of aliasing a
      frame temporary.
    - Add regression tests for repeated field reads and for a `text` parameter
      stored into a struct.

    #### Effort

    Medium.

    #### Depends on

    Relates to [T-040] (the `text` ownership model).

14. **[T-043] `value at` on a pointer in test code reaches a symbol-lookup ICE**

    #### Status

    ✅ Done — resolved from the IR scope map and initializer type

    #### Resolution

    Pointer definitions now refine their IR type from the `pointer to <variable>`
    initializer (and the generated address type) before the symbol-DB fallback, so
    `VarInfo.var_type` carries `ptr<T>` for function locals, case locals, and
    suite globals. `resolve_value_at_type` / `try_resolve_value_at_type` consult
    that scope map first and treat `pointer_to_type` as a variable name when they
    fall back to the database. Covered by
    `test_case_local_pointer_value_at_resolves`,
    `test_suite_level_pointer_value_at_resolves`, and
    `test_function_local_pointer_value_at_in_assert_resolves`.

    #### Source

    `src/ir_gen.rs` `IrGenerator::resolve_value_at_type`, and the IR-generation
    scope for `test case` / `test suite` code

    #### Problem

    `unsafe value at p` reaches an internal compiler error (ICE) when `p` is
    declared in test code. A case-local pointer reports
    `value at: variable 'p' not found in symbol manager`; a suite-level pointer
    reports the same for its own name (`'slot'`). The identical function-local
    program runs and prints the expected value.

    ```lale
    test suite S
        var origin as i32 = 7
        test case read
            var p as pointer = pointer to origin
            assert unsafe value at p == 7
        end test case
    end test suite
    ```

    `resolve_value_at_type` calls `symbols.lookup_var_symbol`, and during IR
    generation the manager resolves names in module scope: a case local is not a
    module global, and a suite variable is keyed by its suite name with
    `is_global = 0`. Neither is found, so the compiler aborts instead of
    producing code or a diagnostic.

    #### Fix
    - Resolve the pointer's target type from the IR generator's own scope map,
      which already tracks case locals and the pushed suite scope, before falling
      back to the symbol database.
    - Alternatively, pass the target type from semantic analysis into
      `generate_value_at` so the lookup is unnecessary.
    - Keep the ICE only for a genuinely impossible state; a resolvable pointer in
      test code is a compiler gap, not an internal inconsistency.
    - Add tests for `value at` on a case-local pointer and on a suite-level
      pointer.

    #### Effort

    Small–Medium.

    #### Depends on

    None directly. Test-mode code generation only; unrelated to LDP-0003.

15. **[T-044] Enum payloads use a fixed eight-byte-word slot (tagged-union layout)** ✅ Resolved

    #### Status

    ✅ Resolved — an enum value's payload survives construction, storage, copying,
    returning, matching, and destruction, and a variant may carry an `array of T`.

    #### Resolution

    The enum's struct is a **byte-sized slot**: the discriminant at offset 0 and
    `ceil(max variant payload bytes / 8)` i64 words after it, so a `text` payload
    (24 bytes) or a descriptor fits. A variant value converts to its enum type by
    being written at the start of an enum-sized slot and read back. Variant payload
    fields are **word-aligned** (`StructDef::word_aligned`, an internal ABI detail),
    so a sub-word field keeps its value, and each payload field is stored with its
    own type: a descriptor or lexicon lands word by word, a struct field is laid
    out recursively, and a scalar occupies its word. Everything that reads a
    payload goes through the **active variant's** layout:

    - Loading an enum value reads the discriminant and reconstructs the active
      variant struct from those fields, so every payload field comes back in its
      register shape. Indexing the enum's flat i64 words would shift every field
      after a multi-word payload (`Named(text)` then `i64` read the `i64` as 0).
    - `switch` binds each payload field as the **address** of that field in the
      enum's storage. Mutations through the binding — `grow`/`shrink`, lexicon
      insertion/removal, reassignment — write through to the enum, and a
      reassignment releases the old payload first. An addressable scrutinee is
      used in place; any other scrutinee is evaluated once into an owning spill
      slot released with the statement. `borrowed_bindings` keeps the frame cleanup
      off the alias, a return copies, and a name bound by every arm shares one
      pointer slot so a post-switch read sees the executed arm.
    - `collect_text_allocas` spills the enum value into its slot, loads the slot
      as the active variant struct, and walks the variant-relative field path to
      each text leaf, so a **direct** or struct-typed `text` payload is released
      exactly once (T-054).
    - `type_owns_dynamic_array` / `type_owns_heap_data` see through an enum to its
      variants, so an enum that owns a payload is copied and destroyed like any
      other owning aggregate.
    - `emit_register_value_destroy` and `clear_enum_value` dispatch on the
      discriminant to destroy or hand over the active variant's owned fields.
    - A variant constructor **copies** a `text`/owning argument that names a place
      (a variable, field, or element) instead of moving it, so the source stays
      valid and the constructed value owns its own buffer.
    - A fill clause **accepts a variant value** directly: a variant constructor
      returns a value of the enum type, so `filled with Nothing` needs no `as`.
    - The enum-variant gate for `array of T` fields is lifted.

    Tests: `tests/declarations/enum_tests.rs` (text and array payload ownership,
    array-payload round trip, returning an enum local, write-through round trip)
    and the switch payload tests in `tests/control_flow/switch_tests.rs`.

    #### Follow-up and notes

    Follow-up [T-054] — ✅ fixed (2026-11-27): the text pass now walks the active
    variant's field path and releases every `text` leaf, not only the field's
    first word. A sub-word payload field (`i8`, `bool`, `u8`) keeps its value
    because a variant struct is word-aligned (ABI_SPECIFICATION.md §2), and a fill
    clause accepts a variant value directly: a variant constructor returns a value
    of the enum type, so `filled with Nothing` needs no `as` conversion.

    Follow-up (2026-12-21): `switch` payload bindings are now true write-through
    aliases of the enum's field storage (previously a copied descriptor, so
    `grow`/`shrink` or lexicon insertion updated only the binding and leaked the
    old buffer). Reassigning a binding releases the old payload; an rvalue
    scrutinee is evaluated once into an owning spill slot released with the
    statement. `tests/control_flow/switch_tests.rs` and
    `tests/runtime/lexicon_runtime_tests.rs` pin the array, lexicon, text, struct
    payload, rvalue-scrutinee, reassignment, and shared post-switch binding cases.

    #### Original problem

    Every enum type was registered as a struct of `1 + max(field count)` `i64`
    fields, while each variant was registered with its real field types. A value
    of an enum type was stored through the variant's layout but loaded through the
    enum's all-`i64` layout, so any payload wider than eight bytes lost its
    representation. `Named("x")` (a `text` payload, 24 bytes) already failed, and
    a dynamic-array variant field stayed gated in semantic analysis.

    #### Source

    `src/ir_gen.rs` (`generate_enum_constructors`, `generate_enum_switch`,
    `collect_text_allocas`, `clear_enum_value`, `type_owns_*`),
    `src/semantic_analysis/analyzer.rs` (`visit_enum_def`), and
    `src/interpreter.rs` (`load_complex_mem`, `store_value`, `store`/`load` per-entry
    semantics).

    #### Depends on

    None. Unblocks the enum-variant half of the LDP-0003 array work.

16. **[T-045] A dependency module's semantic diagnostics are dropped**

    #### Status

    ✅ Done (2026-11-27) — `main.rs` now accumulates `(module path, error)` and
    `(module path, warning)` across the compilation-order loop, prints each
    against the module's own file, and fails compilation on any error. The root
    analyzer still supplies the results fed to `OwnedAnalyzer`.
    `test_dependency_module_semantic_error_is_reported` pins the behaviour.

    #### Source

    `src/main.rs` (the per-module analysis loop: only the root module's
    `get_errors` / `get_warnings` are kept) and the `OwnedAnalyzer` it builds

    #### Problem

    Each module is analysed by its own `SemanticAnalyzer` against the shared
    `SqliteSymbolManager`, but the loop assigns `root_errors` and
    `root_warnings` only when `module_id.path() == canonical_source`. Every
    diagnostic produced while analysing a `use`d module is discarded, so a
    dependency that breaks a language rule compiles silently. Reproduced with
    a module carrying `export C fn bad_array(xs as array of i32)`, a `text`
    parameter, and an enum parameter: importing another symbol from it printed
    the program's output with no error. The rules re-checked during IR
    generation still fail (`export C fn` added that backstop for the C-ABI rules),
    but every other rule — escape checks, freeze, units, element types — is
    unprotected in dependency modules. The loop already has each module's
    display name, so the information to report at the right file exists.

    #### Fix
    - Accumulate `(module display name, SemanticError)` across the
      `compilation_order` loop (and the same for warnings), then print and
      fail on a non-empty collection, using the module's own path instead of
      the root's `display_name`.
    - Keep the root analyzer's results as the ones fed to `OwnedAnalyzer` for
      code generation; it already sees the whole shared database.
    - Add an integration test: a `use`d module with a semantic error must fail
      compilation and name that module.

    #### Effort

    Small–Medium (~0.5–1 d) for the reporting change. The open risk is that an
    existing dependency (stdlib, builtins) relies on its diagnostics being
    ignored; the new test and a full run will show that.

    #### Depends on

    Related to [T-015] (error-reporting pipeline).

17. **[T-046] `#unit of` ICEs on anything but a global or a member field** ✅ Resolved

    #### Status

    ✅ Resolved (2026-11-22) — an expression operand works, so LDP-0003 P1.10
    and M1.01 are unblocked. The original restriction was structural: the
    `UnitComputer` runs in semantic analysis, while the `#unit of` lowering
    lived in IR generation, which resolved only identifiers and member fields;
    a local had no unit at that layer and any other expression had no lowering
    at all.

    #### Source

    `src/ir_gen.rs` (`unit of` / `UnitOf` expression generation) and the
    semantic analysis that should fold the operand's unit

    #### Problem

    `#unit of` resolves only an identifier bound to a **global** and a member
    field. A function-local variable reaches `internal compiler error: unit of
operator applied to undefined variable 'x'`; a function call
    (`#unit of determinant(m)`) reaches `internal compiler error: unit of
operator on non-identifier expression`. The proposal's acceptance matrix
    uses exactly those spellings: **P1.10** (`#unit of determinant(m)` is
    `<K³>`) and **M1.01** ("verify with `#unit of` at compile time"). The unit
    _semantics_ are correct and tested through declared types
    (`var d as f64 in <K*K*K> = determinant(k3)`), so the matrix cannot be run
    as written, but no unit is computed wrongly.

    #### Fix
    - Fold `#unit of` in semantic analysis (where `UnitComputer` already runs)
      for every expression and emit a compile-time text constant; keep an IR
      path only for what the analyzer cannot decide.
    - Cover a local variable, a function call, a member field, an index chain,
      and a binary operation; keep the existing global behaviour.
    - Add P1.10 and M1.01 in their proposal spelling.

    #### Effort

    Medium (~1–2 d).

    #### Depends on

    LDP-0003 §3.7 / §7.6 / §7.8. Related to the extraction-operator notes in
    [T-037], which assume `#unit of` is a read-only query.

18. **[T-047] Reciprocal unit spellings cannot be written**

    #### Status

    🟢 Not started — pre-existing; surfaced while implementing LDP-0003's determinant/inverse work

    #### Source

    `src/grammar/lale.pest` (the `unit` / `unit_symbol` rules) and
    `src/semantic_analysis/unit_computer.rs`

    #### Problem

    The unit computer produces reciprocal units — `inverse(m)`'s elements
    carry the reciprocal of the element unit (LDP-0003 §3.7) — but the source
    grammar has no spelling for one: `var k as f64 in <1/K> = 0.5` is a parse
    error. A reciprocal unit can therefore only be observed indirectly (an
    assignment to a product that cancels it, as
    `determinant_and_inverse_follow_the_unit_rule` does), never declared, and
    once [T-046] lands the proposal's own check `#unit of inverse(m)` would
    have no readable spelling to compare against `<1/K>`.

    #### Fix
    - Accept the intended spelling `<1/K>` in the unit grammar (a leading
      `1/`, or an equivalent `^-1` suffix), normalize it in `UnitComputer`,
      and make the two forms compare equal.
    - Keep precedence consistent with `/` and `^` (`1/kg/m/s^2`,
      `1/(kg*m)`).
    - Tests: declare a reciprocal unit; pass it to a parameter; assert
      `#unit of` after [T-046].

    #### Effort

    Medium (~1–2 d).

    #### Depends on

    The grammar is independent; the observable `#unit of` check follows
    [T-046].

19. **[T-048] Nested field assignment targets are rejected with a misleading diagnostic** ✅ Resolved

    #### Status

    ✅ Resolved (2026-11-22). A nested field path is rebuilt from the root value:
    an owning element, a whole field, a nested `inline` field, a nested `text`
    field, and `grow`/`shrink` all reach the origin.

    #### Source

    the assignment-target grammar and `SemanticAnalyzer::visit_assign`'s target
    typing

    #### Problem

    A chain of fields cannot be assigned: `o.inner.name = 9` — two struct
    fields, no array involved — reports `Type mismatch in assignment to 'o':
variable has type 'Outer' but value has type 'unknown'. Use explicit
conversion: 9 as Outer`. The value is a plain `i32` literal, and the
    target path was not resolved, so the error blames the outermost variable
    and suggests an impossible conversion (`9 as Outer`). The same read
    (`o.inner.name`) works, and `x[i].field = 9` is a parse error. [T-032]
    row 4 tracks the read/assign postfix mismatch; this item records the
    **diagnostic** defect and the field·field·index shape
    (`o.inner.items[2] = 9`).

    #### Fix
    - Report an unresolved target path by naming the segment that failed,
      instead of a type mismatch against the first segment.
    - Extend assignment targets to the same postfix chain as expressions
      (tracked as [T-032] row 4).
    - Tests: `o.inner.name = v` (assign and read), `o.inner.items[2] = v`,
      `x[i].field = v`, and the diagnostic for an unresolvable chain.

    #### Effort

    Small for the diagnostic; the target extension is [T-032] row 4.

    #### Depends on

    [T-032] row 4 for the full feature. The diagnostic can be corrected on its
    own.

20. **[T-049] The module API is not enforced at call sites**

    #### Status

    🟢 Not started — pre-existing; surfaced by the LDP-0003 `export C fn` work

    #### Source

    `SemanticAnalyzer` call resolution and
    `SqliteSymbolManager::lookup_function` (`WHERE simple_name = ?1 LIMIT 1`)

    #### Problem

    A call resolves any function in the shared symbol database by simple name,
    not by what the current module defined or imported. A module that `use`s
    one symbol from another can therefore call any other function of that
    module — and, because the database is process-wide, a function of any
    loaded module — without importing it. The `use` export list is enforced
    for `use` statements, not for calls. For the LDP-0003 `export C fn` work this means the
    C/Lale split is enforced through `use` only: a C-ABI export is absent from
    a module's export list, but a direct call still resolves.

    #### Fix
    - Resolve a call against the current module's own definitions, its
      imported symbols, and the builtins; otherwise report that the symbol
      was not imported.
    - Keep module-qualified access (`math.double`) as the explicit path.
    - Relates to [T-007] (signature-keyed lookups) and [T-031] item 5 (`use`
      vs `import fn`).

    #### Effort

    Medium (~2–4 d).

    #### Depends on

    [T-007] (the lookup key) and [T-031] item 5 (the `use` / `import fn`
    decision).

21. **[T-050] Module-level constants: both array forms fold**

    #### Status

    ✅ Done (2026-11-22) — **§2.1.6 is complete**: the rule is enforced, every
    admitted initialiser is emitted as static data (module load allocates
    nothing), and every constant-in-principle form the clause covers — arrays
    included — folds. The folder extension of the same date added shifts,
    bitwise operators, `invert`, floating-point `^`, text `~`, `size of`,
    constant aggregate reads, and `value of` over a present constant optional
    (scalar or aggregate payload).

    Two exclusions remain, both general (non-array) limitations: an integer `^`
    (a runtime representation bug, tracked under Code Quality) and a member read
    rooted at a struct/enum global.

    #### Source

    `src/semantic_analysis/analyzer.rs` (`needs_constant_global_initializer` /
    `is_constant_initializer`, seed mutation tracking) and the IR constant
    folder (`element_constant` / `dynamic_array_constant` in `src/ir_gen.rs`).

    #### Problem

    §2.1.6 requires a module-level `var` initialiser to be a compile-time
    constant. Historically `var nums as array of i32 = [make(), 2]` and
    `var x as i32 = make()` were both accepted and constructed at module load.

    #### Done (2026-11-22)
    - Gate: the scalar family, `text`, `binary`, optional variants, and arrays.
    - Fixture migration: about 240 fixtures migrated in one increment.
    - **Array seed copies**: `var copy as array of T = seed` folds by copying the
      seed's static initialiser. The analyzer admits it only when `seed` is a
      constant array global that is never reassigned, grown, shrunk, aliased
      (`ref to` / `pointer to` / passing a reference to it / reading `.ptr`),
      element-written, or exported anywhere in the module. The check is deferred
      to the end of the module, so a write in a later function still counts.
    - **Enum arrays**: `[Nothing as Thing, Named("x") as Thing]` folds through a
      new `Constant::Variant` (IR model, printer/parser, interpreter
      materialiser). The variant's discriminant and payload words match the
      runtime constructor's layout, so a folded value reads back identically. A
      uniform fill of a variant (`of 10 elements filled with Point`) folds
      through the same path; a typed element position supplies the enum type,
      so the `as Enum` conversion is optional there.
    - **Aggregate reads**: `xs[2]`, a row (`m[2]`), a struct field of an element
      (`pts[2].x`), `size of` (text literal / constant text / constant array /
      any typed value's ABI storage size — a struct, enum, or optional
      included), and `value of` over a present constant optional all fold. Read
      mutation is checked at the end of the module, like a seed copy.
    - **Optional constants**: `Constant::Optional` (IR model, printer/parser,
      interpreter materialiser) makes an optional global's initialiser static:
      `optional some 5` / `optional none`, including an optional array literal.
      That fixed a latent crash: `var o as i32? = 5 as i32?` used to emit
      `const i32? 5`, which no store can place.
    - **Bit-oriented and textual folds**: shifts, bitwise `and`/`or`/`xor`,
      `invert`, floating-point `^`, and text `~` fold through the shared
      `const_eval` core in both folders, so the gate and the IR agree. The
      declared type is threaded into the IR folder, so nested bare-literal
      arithmetic (`(5 + 5) * 2`) folds too.
    - **Latent bugs fixed**: an element or field write stored the written value
      as the root variable's constant (`seed[1] = 9` made `seed` look like
      `Int(9)`); only a whole-variable assignment updates the constant now. And
      a `var` declared inside a loop body no longer keeps its initialiser's
      constant (nor is it gate-checked), because it is re-initialised on every
      iteration.
    - **`size of` used a scalar default**: the old helper fell back to 8 bytes for
      any type outside its scalar table, so `size of` a 12-byte struct reported 8. It now reads the module's ABI layout, which also makes aggregate sizes
      foldable; an operand with no type of its own (a bare array or numeric
      literal) is a compile-time error instead of a meaningless default.
    - Tests in `tests/runtime/static_folding_tests.rs`: static seed copies, copy
      independence, mutation/alias/grow rejections, enum arrays (text and scalar
      payloads), bit/shift/power/concat folding, `size of`, aggregate reads,
      constant optionals, and the IR round-trip.

    #### Not folded (conservative)

    An integer `^` is not folded: the interpreter converts both operands to
    `f64` while the instruction keeps the integer result type, so a folded value
    would disagree with the program. A member read rooted at a struct or enum
    global (whose initialiser need not be constant) is not folded either
    ([T-052]). Both are general limitations, not array ones; each needs a
    semantic fix or folder support before the gate can admit it.

    #### Effort

    Done.

    #### Depends on

    Nothing.

22. **[T-051] Bounds-check and implementation-status documentation is stale**

    #### Status

    ✅ Done (2026-11-22) — documentation only

    #### Source

    `doc/ARCHITECTURE.md §5.12`; `doc/proposals/LDP-0003-dynamic-arrays-and-views.md`
    §4.1 / §8.1.1.

    #### Problem

    `ARCHITECTURE.md §5.12` said bounds checks are debug-only, but the
    interpreter also traps under `--release` (matching LDP-0003 §2.1.4). The
    proposal's §4.1 and §8.1.1 still said nothing was implemented.

    #### Done
    - `ARCHITECTURE.md §5.12` states that bounds checking is always on, in debug
      and release builds alike.
    - LDP-0003 §4.1 is labelled as the historical gap list, and §8.1.1 records
      the 1.0.0 completion state.

23. **[T-052] A member read of a constant struct/enum global does not fold**

    #### Status

    🟢 Not started — coverage only; the read is rejected, never wrong

    #### Source

    `src/semantic_analysis/analyzer.rs` (`needs_constant_global_initializer`,
    `is_constant_aggregate_read`) and `IrGenerator::constant_aggregate` /
    `element_constant` in `src/ir_gen.rs`.

    #### Problem

    A module-level initialiser may read out of a constant array global, including
    a field of one of its elements, but the same field read rooted at a plain
    struct or enum global is rejected:

    ```lale
    type Point
        x as i32
        y as i32
    end type

    var pts as array of Point = [Point(1, 2), Point(3, 4)]
    var a as i32 = pts[2].x        // folds

    var p as Point = Point(1, 2)
    var b as i32 = p.x             // rejected: "computed when the program runs"
    ```

    The cause is the rule, not the folder: `needs_constant_global_initializer`
    covers scalars, `text`, `binary`, and arrays, but not a named aggregate. A
    struct or enum global may therefore be built at module load from runtime
    values, so its fields are runtime facts at every use and the gate must reject
    the read. The folder can already materialise a `Constant::Struct` /
    `Constant::Variant`, so the IR side is ready.

    This is a coverage limit, not a soundness bug. It is not array-related (the
    array-rooted form works), and it does not block LDP-0003 §2.1.6, whose clause
    is enforced.

    #### Fix

    Two options, differing in language surface:

    1. **Track constant aggregate bindings (additive).** Record the name of a
       module-level struct/enum global whose own initialiser is a constant
       constructor — the same pattern `constant_optional_aggregates` already uses
       for optionals — and admit a field read rooted at such a binding under the
       existing end-of-module never-mutated check. A global built at load time
       stays rejected, so no accepted program changes.
    2. **Require constant initialisers for struct/enum globals.** Extend
       `needs_constant_global_initializer` to named types, mirroring arrays. This
       is the principled rule and would make every aggregate global static, but
       it is a language restriction (`var p as Point = make_point()` at module
       scope becomes a compile error), so it needs a fixture migration and a
       migration note.

    Option 1 closes the folding gap without changing what is accepted; option 2
    also removes the “an aggregate initializer is not yet guaranteed to be
    static” caveat in `lale.md`.

    #### Tests
    - `var p as Point = Point(1, 2); var b as i32 = p.x` folds, the global
      carries a literal, and `@main` allocates nothing.
    - The same read on an enum global folds.
    - A struct global initialised from a function call still rejects the read.
    - A struct global written anywhere in the module rejects the read (deferred
      check).
    - An array-rooted read (`pts[2].x`) still folds.

    #### Effort

    Small (~0.5 d) for option 1; Medium (~2–4 d) for option 2 with the fixture
    migration.

    #### Depends on

    Nothing. Reuses the deferred constant-read machinery from [T-050].

24. **[T-053] A failing `assert` aborts with an interpreter operand error instead of its message**

    #### Status

    ✅ Done — `write` now receives the message's data pointer and byte length

    #### Resolution

    `generate_assert` uses `IrBuilder::const_string_ptr(msg)` and `msg.len()`
    instead of passing the `text` struct to `write`. Covered by the updated
    `test_assert_fails_in_debug` and
    `test_failing_equality_assert_reports_message_in_normal_program`.

    #### Source

    `src/ir_gen.rs` `generate_assert` (the non-test failure branch) and
    `src/interpreter.rs` `get_ptr_arg` / the `write` extern handler.

    #### Problem

    In a normal program (outside a `test case`), a false assertion takes the
    branch that is meant to write

    `Assertion failed: assert <condition> at <file>:<line>`

    to stderr and exit with status 1. That branch builds the message with
    `IrBuilder::const_string`, which returns a **`text` value** (a three-word
    struct), and passes it straight to `write` as the `buf` argument, whose
    parameter type is `pointer`. The interpreter's `write` handler reads that
    argument with `get_ptr_arg`, which accepts a pointer, a string literal, an
    integer, or a `uint` — not a text struct — so the failure path aborts with

    `compiler error: Execution failed: expected pointer or string, got Some(Struct("text", …))`

    instead of printing the assertion message. The exit status then comes from
    the interpreter's error path, not the intended `1`.

    `assert` inside a `test case` is unaffected: it lowers to `TestFail`, whose
    handler formats the message itself. Successful assertions are unaffected.

    Reproduction (any failing assertion works; the optional array is only an
    example):

    ```lale
    fn check() returns nothing
        var p as array of i32? = [1, 2]
        assert p has no value
    end fn

    check()
    ```

    `assert x == 2 as i32` after `var x as i32 = 1` fails the same way.

    #### Fix

    Pass the message's **data pointer** and byte length to `write`, not the text
    value: `IrBuilder::const_string_ptr(msg)` emits the pointer word, and
    `msg.len()` is the byte count. Alternatively extract the text's `ptr` word
    and byte counter from the struct, as the ordinary `write` path does. Add a
    runtime test that runs a failing assertion in a normal program and expects
    the exact `Assertion failed:` line on stderr and exit status 1, with no
    `expected pointer or string`.

    #### Tests
    - A failing `assert cond` prints `Assertion failed: assert <cond> at
<file>:<line>` and exits 1.
    - A failing `assert a == b` prints the same form (the expected/found detail
      is a test-mode feature).
    - A successful `assert` still exits normally.

    #### Effort

    Small (~0.5 d), including the regression test.

    #### Depends on

    Nothing.

25. **[T-054] An enum payload that is a struct with more than one `text` leaks all but the first**

    #### Status

    ✅ Done (2026-11-27) — the text pass collects **one path per `text`/`binary`
    leaf** (`collect_text_field_paths`), walking nested structs and optionals. In
    each case it spills the enum value into a slot of the enum type, loads the
    slot **as the active variant struct**, and extracts the leaf by its
    variant-relative field path. The destructor uses the same variant-load
    pattern and extracts each owning payload field by its variant field index
    (`clear_enum_value`'s pattern). Verified by
    `enum_variant_with_two_text_fields_releases_both`,
    `enum_variant_with_text_after_a_scalar_releases_both_texts`, and
    `enum_payload_struct_with_two_text_fields_releases_both`.

    #### Source

    `src/ir_gen.rs` `collect_text_allocas` (the enum arm) and the enum arms of
    `emit_register_value_destroy`.

    #### Problem

    The enum text pass treats every owning payload field as a direct `text`: it
    extracts field 0 of the field's value as a `raw_ptr` and stores it in one
    slot. When the field type is a **struct** with its own owning fields, that
    word is the struct's first text pointer, and every later pointer is never
    collected.

    ```lale
    type Payload
        a as text
        b as text
    end type

    enum E
        One(Payload)
        Zero
    end enum

    fn show(copy e as E) returns nothing
        switch e
            case One(p):
                write p.a
            case Zero:
                write "zero"
        end switch
    end fn

    var e as E = E.One(Payload("aa", "bb"))
    show(e)
    ```

    The run prints `aa` and reports one leaked 3-byte buffer (`"bb"`). The copy
    side is correct: `emit_owned_value_copy_guarded` dispatches on the active
    variant and copies every owning payload field. The leak is in destruction.

    #### Fix

    Load the active variant struct from a slot — the pattern `clear_enum_value`
    and the compiled enum copy use — then recurse into each owning payload field
    with `collect_text_allocas`, pushing every pointer into `out` instead of
    overwriting one slot. Keep the null initialization for a variant with no
    text.

    #### Tests
    - The program above reports no `HEAP LEAK`.
    - A variant with a direct `text` payload still frees exactly once.
    - A fieldless variant stays a no-op.
    - `--roundtrip` variant.

    #### Effort

    Small (~0.5–1 d), including the regression tests.

    #### Depends on

    Nothing. Extends [T-044]'s payload-slot work; the copy half is done.

26. **[T-055] Struct-field assignment aliases a stored owning value and leaks the old field**

    #### Status

    ✅ Done (2026-11-27) — the two-segment field path and `rebuild_field_value`
    now copy a stored owning RHS (`emit_owned_value_copy`) and release the
    overwritten field (`emit_owned_text_destroy` + `emit_owned_value_destroy`)
    before the store. Verified by
    `struct_field_assignment_from_a_stored_text_is_a_copy` and
    `nested_struct_field_assignment_copies_and_releases`.

    #### Source

    `src/ir_gen.rs` `try_generate_assign` (the non-array struct-field fallback
    around `field_ptr`) and `rebuild_field_value`'s field arm.

    #### Problem

    The field-assignment path copies a value only when it **references an array
    element**. A value read from ordinary storage is stored as-is, although the
    field then shares a buffer the source still owns (LDP-0003 §3.1.1), and the
    field being overwritten is never released.

    ```lale
    type Person
        name as text
    end type

    fn check() returns nothing
        var p as Person = Person("Bob")
        var s as text = "Alice"
        p.name = s
        write s
    end fn

    check()
    ```

    `write s` prints `Alice` — the field and the variable share one buffer — and
    the run reports one leaked 4-byte buffer: the overwritten `"Bob"`. At scope
    exit both owners free the shared `"Alice"` buffer (the allocator tolerates
    the second free). Reading `p.name` before `s` makes the aliasing visible as a
    dangling `s`, because a `text` field read currently releases the field's
    buffer ([T-042]).

    A field assignment from a literal has the same old-field leak:
    `p.name = "Alice"` reports the 4-byte `"Bob"` leak even though the new value
    is an rvalue.

    #### Fix

    In the non-array field/element assignment path:
    - Copy an owning RHS that reads stored storage
      (`expr_reads_stored_owning_value`) with the compiled
      `emit_owned_value_copy`, not only an array-element reference.
    - Release the overwritten field before the store, with the same two-step
      split as scope exit: `emit_owned_text_destroy` unless the field type owns
      a dynamic array, then `emit_owned_value_destroy` / the register
      destructor.
    - Apply the same rule in `rebuild_field_value`'s field arm for nested field
      paths.

    #### Tests
    - `p.name = s`; `write s` prints `Alice`, and the run reports no leak.
    - `p.name = "Alice"` releases the old `"Bob"` (no leak).
    - A field whose struct also owns a dynamic array follows the same rules.
    - `--roundtrip` variants.

    #### Effort

    Small (~0.5–1 d).

    #### Depends on

    Nothing. Relates to [T-040] (whole-variable reassignment), [T-042] (field
    reads), and [T-048] (nested field targets).

27. **[T-056] Assigning a non-optional value to an optional scalar silently clears it**

    #### Status

    ✅ Done (2026-11-27), decision (a) **wrap** — `coerce_optional_assignment`
    wraps a non-optional RHS into a present optional at every assignment site:
    a local or imported variable, an array element, the two-segment field
    path, a nested field path, and a storage reference target written with
    `value at r = v`. `nothing` still clears
    and an optional RHS still copies. Verified by
    `test_optional_scalar_assignment_wraps`,
    `test_optional_scalar_ref_parameter_assignment_wraps`,
    `test_optional_scalar_struct_field_assignment_wraps`, and
    `test_optional_scalar_nested_field_assignment_wraps`.

    #### Source

    `src/semantic_analysis/analyzer.rs` (assignment typing) and the optional
    assignment lowering in `src/ir_gen.rs`; `lale.md` § Optional Types.

    #### Problem

    An optional scalar accepts a non-optional right-hand side and then reports
    itself absent:

    ```lale
    var o as i32? = 1 as i32
    o = 5 as i32
    write o has value
    ```

    prints `false`. The same happens when the RHS is an `i32` variable or a
    function returning `i32`. `o = nothing` clears correctly, `o = q` with
    another `i32?` copies correctly, and optional **array** assignment is
    correct; the defect is specific to a non-optional scalar RHS.

    `lale.md` states that a value is auto-wrapped when it initialises an
    optional. Assignment is not specified, so silently clearing is neither of
    the two defensible behaviours (wrap or reject).

    #### Decision

    **Decided: (a) wrap** (2026-11-27). Options considered:

    (a) **wrap** — assign a present optional, consistent with initialisation
    (chosen);
    (b) **reject** — a located type error requiring an optional RHS;
    (c) **document** the clear as intended — not recommended; it contradicts
    the initialisation rule.

    #### Fix (for (a))

    Wrap the RHS before the store for a direct optional scalar target, a struct
    field, an array element, and a storage reference target written with
    `value at r = v`. `nothing` still clears, an optional RHS still copies, and a
    wrong-typed RHS is still rejected.

    #### Tests
    - `o = 5 as i32`, `o = x` (variable), `o = f()` (return) → present with the
      new value.
    - `fn set(x as ref of i32?)` called as `set(ref to o)` with
      `value at x = 5 as i32` → present after the call.
    - `o = nothing` → absent; `o = q` (`i32?`) → copy.
    - Optional-array assignment and the C3-2 equality tests unchanged.

    #### Effort

    Small (~0.5–1 d).

    #### Depends on

    Nothing. Adjacent to LDP-0003 C3-2; not caused by the array work.

28. **[T-057] ABI descriptor stability across compiler versions is not stated**

    #### Status

    ✅ Done (2026-11-27), decision (a) **version-scoped layout** —
    `ABI_SPECIFICATION.md` §3.2 states the layout invariants (pointer width,
    alignment, padding, endianness, allocator ownership) scoped to the compiler
    that emits them, with no cross-version promise until a second backend or an
    older compiler exists.

    #### Source

    `doc/ABI_SPECIFICATION.md` §3.2 (the dynamic-array descriptor) and
    `doc/roadmap.md` §3.2 deliverable 7.

    #### Problem

    The descriptor layout is specified, but the specification does not say
    whether that layout is a compatibility promise across compiler versions.
    The first external review asks for one complete contract: target pointer
    width and alignment, integer representation and endianness, struct padding,
    descriptor compatibility, and the guarantees for foreign allocators and
    deallocators.

    #### Decision

    **Decided: (a) version-scoped layout** (2026-11-27). Options considered:

    (a) **version-scoped layout** — document the invariants for the compiler
    that emits them, with no cross-version promise (chosen: a promise cannot
    be tested until a second backend or an older compiler exists);
    (b) **promise compatibility** from 1.0.0 onward and add a fixture that pins
    the offsets.

    #### Fix

    Add the layout invariants (pointer width, alignment, padding, endianness,
    allocator ownership) to `ABI_SPECIFICATION.md` §3.2 and record the chosen
    promise next to them; align the wording of roadmap §3.2 deliverable 7.

    #### Tests

    Documentation review. For (b), an offset / `size of` fixture per supported
    host.

    #### Effort

    Small (~0.5 d).

    #### Depends on

    The 1.0.0 ABI freeze.

29. **[T-058] A write through a reference or field is reported as “unused”**

    #### Status

    ✅ Done (2026-11-27) — a write to an indexed or field target now marks the
    root binding used; a plain whole-variable assignment keeps the existing
    warning.

    #### Source

    The unused-variable analysis in `src/semantic_analysis/analyzer.rs` (the
    `used` set populated by identifier reads).

    #### Problem

    ```lale
    fn f() returns nothing
        var xs as array of i32 = [1, 2]
        var r as ref of array of i32 = ref to xs
        r[1] = 9
        write xs[1]
    end fn
    ```

    reports `Unused variable 'r'`, although the indexed write is a genuine use
    of the reference. A struct variable mutated only through a field write is
    reported the same way.

    #### Fix

    Count a write to an indexed or field target rooted at the variable as a
    use. Keep the warning for a binding that is never read and never written
    through; the plain scalar case (`var x …; x = 5` with no read) keeps its
    current warning.

    #### Tests
    - Reference used only for a write through it → no warning.
    - Struct field write only → no warning.
    - A truly unused binding → warning unchanged.
    - The plain scalar assignment case → warning unchanged.

    #### Done
    - `visit_assign` marks the root binding used when the target has indices or
      a field path (`src/semantic_analysis/analyzer.rs`).
    - Tests: `test_reference_used_only_as_a_write_handle_is_not_unused`,
      `test_struct_used_only_through_a_field_write_is_not_unused`, and
      `test_plain_assignment_without_a_read_still_warns`
      (`tests/semantics/unused_warnings_tests.rs`).

    #### Effort

    Small (~0.5 d).

    #### Depends on

    Nothing.

30. **[T-059] Composite output formatting: units in `write` vs `debug`, bare unit text, struct braces, and binary placeholders**

    #### Status

    ✅ Implemented (2026-12-23) — **1.0.0 gate** cleared. The shared formatter now
    also renders lexicons in the agreed non-JSON shape (`{"key": value}` for text
    keys, `key => value` for future non-text keys).

    #### Source

    `src/ir_gen.rs` (`generate_struct_json`, `generate_debug`, `format_dynamic_array_json`, `value_to_text_ptr`, enum formatting), `src/ast/builder.rs` (`build_unit` stores `<...>`), `doc/lale.md` (§ Composite Type Formatting, Formatting Rules, units), `examples/complex.lale`, and the affected tests (`tests/stdlib_io/composite_json_tests.rs`, `tests/runtime/unit_query_tests.rs`, `tests/runtime/struct_layout_tests.rs`).

    #### Problem

    `write`/embedded output and `debug` output are not coherent across scalars, arrays, and user-defined types:

    - `write Δt` prints `0.05` and `write p⃗` prints `[20, 0, 15]` (no unit), but `write samples[1]` includes `"unit": "<s>"` for a unit-bearing field.
    - Struct fields print units as `"<s>"` while array debug prints `"m/s"`, and scalar debug prints `in <s>`; the same unit has incompatible spellings.
    - Struct output has doubled braces: `{"Sample": {{"t": ...}, {"x": ...}}}` instead of the documented `{"Sample": {"t": ..., "x": ...}}`.
    - Debug arrays always emit `"unit": ""` when unitless, while debug structs omit the key.
    - `write` struct fields still wrap each value as `{"field": {"value": ...}}`, although `write` carries neither type nor unit metadata; the wrapper is only useful in `debug`.
    - A user-defined `type` may contain a `binary` field (and arrays/enums may contain binary values), but printing it dumps the internal descriptor shape: `{"binary": {{"ptr": {"value": }}, {"bytes": {"value": 4, "unit": "bytes"}}}}`, including an empty pointer value; there is no display placeholder for binary values.

    #### Decision
    - `write`/embedded values print **values only** (no type, no unit), for scalars, arrays, and user-defined types alike. `debug` carries the `value`, `type`, and `unit` information.
    - Omit `"unit"` when there is no unit, for all composites (structs, arrays, future lexicons).
    - Use **bare unit text in all output**: `"unit": "s"`, `in s`, and `#unit of` returns `s` (Option A). Angle brackets remain only in source syntax (`f64 in <s>`, `0.05 <s>`).
    - Fix `generate_struct_json` to emit single-brace field objects as documented: `{"Sample": {"t": {"value": 0.05}, ...}}`.
    - In `write`/embedded output, struct fields print their bare value (`"field": value`), not a `{"value": ...}` wrapper; the wrapper remains in `debug`, where it carries `type`/`unit`.
    - Binary values anywhere in formatted output (struct fields, enum payloads, arrays, future lexicon keys/values) print as a typed placeholder `binary object 1 (4 bytes)` — never the internal `ptr`/`bytes` descriptor and never raw bytes. Numbering is per printed value in first-encounter order (deterministic for insertion order); equal binary contents share a label under content-based dedup, and the label is unquoted so a text value `"binary object 1"` remains distinguishable. **Superseded by LDP-0014 (rev 21):** the default binary representation is now uppercase hex (quoted in composites); the placeholder remains available through `format summary`.

    #### Work
    - Normalize unit text to the bare form for output paths; keep/display `<...>` only when rendering source-syntax units.
    - `generate_struct_json`: include `"unit"` only in debug (`include_types`), use bare unit text, fix the doubled field braces, and omit the per-field `{"value": ...}` wrapper in `write` mode.
    - `generate_debug`: render scalar unit suffix without angle brackets (`... as f64 in s`).
    - `format_dynamic_array_json`: omit `"unit"` when the array is unitless; use bare unit text (already bare).
    - `#unit of`: return the bare unit (`s`, `m/s`, `K³`) rather than `<s>`.
    - Replace the internal-descriptor fallback for `binary` (`value_to_text_ptr` and every composite printer path: struct fields, enum payloads, arrays, future lexicons) with the `binary object N (M bytes)` placeholder and a per-print visitor counter/dedup table; keep `write` values-only and `debug` `type`/`unit` metadata for binary fields.
    - Update `doc/lale.md` (Composite Type Formatting table and examples, unit-query examples, binary display format) and `examples/complex.lale` expectations/comments as needed.
    - The shared formatter now also drives the lexicon pretty printer: text-keyed
      levels print `"key": value`, non-text keys use the pair form `key => value`,
      nested lexicons recurse, and `write`/`debug` share the same rules. The
      output renderer is implemented; LDP-0005 acceptance still awaits further
      testing per its proposal status.

    #### Tests
    - `write samples[1]` contains no `"type"` or `"unit"` keys, prints bare field values (`"x": 1`), and is valid single-brace JSON-shaped output.
    - `debug samples[1]` contains `"type"` and `"unit": "s"` where applicable; unitless fields omit `"unit"`.
    - `debug p⃗` has `"unit": "m/s"` and `debug Δt` renders `... as f64 in s`.
    - Unitless array debug omits `"unit"`.
    - `type Attachment` with a `binary` field prints `binary object 1 (4 bytes)` (and the same in enum payloads/arrays/lexicon values); output contains no `"ptr"`, no nested `"binary"` descriptor, and no raw bytes.
    - Equal binary contents share a label within one print, and the counter resets across prints.
    - `#unit of` expectations updated to bare units (`m`, `m/s`, `K`, `K³`, ...).
    - Existing struct/composite JSON tests pass with corrected braces and unit placement.

    #### Done
    - `src/ir_gen.rs`: `bare_unit_text`, shared `format_value_piece`, corrected
      `generate_struct_json` single-brace and values-only shape,
      `format_lexicon_value` for the agreed lexicon output, unit omission in
      `format_dynamic_array_json`, bare scalar debug units, direct `write` of
      structs/enums/binary/lexicons, and the generated
      `__lale_binary_label`/`__lale_binary_release` helpers implementing the
      per-print content-dedup placeholder `binary object N (M bytes)`.
    - `src/semantic_analysis/analyzer.rs`: `#unit of` folds bare unit text.
    - Tests: `tests/stdlib_io/lexicon_output_tests.rs` (9 tests) covers lexicon
      write/embed/debug shapes, units, optional values, nested struct text
      cleanup, corrected struct output, array unit omission, and binary
      placeholder dedup/reset/leaks;
      the affected unit-query, array, struct, zero-extent, semantics, and
      composite tests were updated to the bare-unit and corrected-brace forms.
    - Docs: `doc/lale.md` formatting sections and lexicon output documentation;
      validation recorded with the change.

    #### Effort

    Small–Medium (~1–2 d).

    #### Depends on

    None (landed 2026-12-23).

31. **[T-060] `text` payload of an enum nested inside another enum leaks at scope exit**

    #### Status

    ✅ Done (2026-12-28) — nested enums are modelled recursively at run time

    #### Resolution

    Replaced the static path walk with a recursive `text_leaf_count` /
    `store_text_leaf_slots` traversal: each enum variant loads the active variant
    and recurses into nested enum fields, writing leaf pointers into slots
    reserved for the maximum leaf count. `collect_text_allocas` uses the same
    traversal, so reassignment and scope exit stay symmetric. Covered by
    `nested_enum_text_payload_releases_at_scope_exit`, the differing-count and
    no-text tests, the switch-binding reassignment test, and a `--roundtrip`
    variant (2026-12-28).

    #### Source

    `src/ir_gen.rs` (`collect_text_allocas`, `collect_text_field_paths`, the enum
    arm that emits per-variant leaf paths) and the text auto-free pass
    (`emit_text_data_auto_free`, `emit_owned_text_destroy`).

    #### Problem

    `collect_text_field_paths` walks struct fields and optional payloads with a
    static field path. When it meets an enum type it looks up the enum's own
    struct definition, which contains only `i64` word slots, so it reports no
    leaves and never enters the nested enum's variants. A `text` payload of an
    enum nested inside an outer enum variant therefore is never collected by
    the scope-exit text pass and leaks:

    ```lale
    enum Inner
        Empty
        Tag(text)
    end enum

    enum Outer
        None
        Wrap(Inner)
    end enum

    fn check() returns nothing
        var o as Outer = Wrap(Inner.Tag("hello"))
        write "done"
    end fn

    check()
    ```

    The run prints `done` and reports `HEAP LEAK: 1 allocation(s) not freed`
    (the 6-byte `hello` buffer). The leak is in destruction, not construction:
    `o` constructs, copies, and switches correctly, and an array or lexicon
    payload nested the same way is destroyed through the typed enum destructor;
    only the separate `text` pass misses the leaf. The same applies when the
    nested enum sits behind a struct field of an outer variant.

    #### Fix

    Let the enum text collection model a nested enum at runtime instead of
    flattening it into a static field path. Recursively compute the maximum
    leaf count for each variant field (an ordinary struct/optional contributes
    its leaves, a nested enum contributes the maximum over its own variants),
    allocate that many null-initialized slots, and have each outer variant
    branch emit the nested enum dispatch — loading the nested variant value and
    storing its leaf pointers into the reserved slot range — before falling
    through to the shared done block. Keep the existing null slot for a variant
    with no text and keep `emit_owned_text_destroy` using the same traversal so
    reassignment and scope exit stay symmetric.

    #### Tests
    - The example above reports no `HEAP LEAK` and prints `done`.
    - Two nested variants carrying different numbers of `text` fields release
      every buffer exactly once.
    - A nested enum with no text variant keeps the null-slot path a no-op.
    - Reassigning a `text` inside a nested enum through a switch binding
      releases both the old and the new buffer at exit.
    - `--roundtrip` variant.

    #### Effort

    Small–Medium (~1–2 d), including the recursion and regression tests.

    #### Depends on

    Nothing. Extends [T-044]'s enum payload work and [T-054]'s text-leaf
    collection.

---

## Design Proposals and Decisions

> Moved from `doc/roadmap.md`. These are the detailed design proposals, audits,
> deferred candidates, and open decisions that previously lived alongside the
> versioned plan. Each carries a stable `[T-###]` id; reference them by id, not
> by position.

### [T-023] Function pointers and indirect `call` — Design Proposal

**Status:** ✅ Implemented (December 2026) — Design A; two follow-ups remain open

**Implemented:**

- Grammar and AST: structural `fn (params) returns ret` type (with parameter
  and return units) and explicit `call cb(args)` indirect calls.
- IR: `IrType::Fn { params, ret }`, `Instruction::FnAddr`, and
  `Instruction::CallIndirect` (print/parse/verify/round-trip).
- Semantic analysis: `pointer to <fn>` resolves a single function or, when
  overloaded, the candidate matching the expected function type; indirect calls
  check argument count, types, units, and return unit; bare `cb(args)` is
  rejected with a hint.
- IR generation and interpreter: `pointer to` emits `FnAddr`, `call` emits
  `CallIndirect`, and `Value::FnPtr(FuncRef)` dispatches internal and external
  targets. A function pointer works in variables, parameters, returns, struct
  fields, globals, and arrays; `--roundtrip` preserves it.
- Tests: `tests/declarations/function_pointer_tests.rs` and the IR round-trip
  suite; docs updated in `lale.md`, `ARCHITECTURE.md` §5.14,
  `IR_SPECIFICATION.md`, and `ABI_SPECIFICATION.md`.

**Resolved open points:**

1. **Extern parameter types** — `import fn signature` accepts `fn (...)`
   parameters and the IR carries the function type. The interpreter rejects a
   callback-taking extern it does not emulate explicitly (unknown extern
   error); a fixed callback allowlist is still future work.
2. **Overload interaction** — `pointer to f` resolves an overloaded `f` by the
   expected function type (variable annotation, assignment, return type,
   struct field, array element, or parameter type). Without a context, the
   ambiguity is reported with the candidate list.

**Remaining open point:** a non-import `fn signature` forward declaration is
not registered by semantic analysis, so `pointer to <forward signature>` is not
supported; define the function before taking its address, matching the existing
forward-call rule.

#### 2.1 Goals

- Take the address (`pointer to`) of a **named top-level Lale function** or an **`import fn` extern**.
- Store that address in a variable, field, or parameter, and call through it.
- Pass a Lale function as a callback to C APIs that take function pointers.
- Do all of the above **without closures or capture semantics**, preserving the
  existing two-scope model and the "no hidden control flow" principle.

#### 2.2 Non-goals (permanent)

- **Closures** — functions that capture their enclosing local scope. Permanently rejected:
  they conflict with the two-scope model (global + function-local) and "no hidden control
  flow".
- **Lambdas** — anonymous inline function literals. Permanently rejected: `pointer to`
  requires a named top-level function, so there is no anonymous-function syntax.
- **Partial application** — capturing some but not all arguments.
- First-class _values_ that are function _bodies_; only **addresses of named functions**.
- Overloading the existing raw `pointer` type to mean "function pointer".

A **typed, non-capturing function pointer** (`fn (...)`) remains first-class: it can be
stored in a variable, passed as a parameter, returned, and called indirectly. Closures and
lambdas are **permanent non-goals**: Version 1.0.0 already covers every use case they would
serve — a named top-level function plus `pointer to`, or the `event`/`handle` model ([T-024]).
There are no open design questions for a feature that is rejected.

#### 2.3 Current state (verified)

There is no function-pointer capability at any layer of the pipeline today:

| Layer       | Finding                                                                                                       |
| ----------- | ------------------------------------------------------------------------------------------------------------- |
| Grammar     | No `call` keyword; `fn_call` target is always a static `qualified_identifier` path                            |
| Grammar     | `type_name` has no function type; `pointer` is the only pointer type (raw, `void*`-like)                      |
| AST         | `FnCall.target` is `Spanned<Vec<String>>` — a name path, not an expression                                    |
| IR type     | `IrType` has `Ptr`, but no function type                                                                      |
| IR call     | `FuncRef` has only `Id` and `External`; `Call`/`CallVoid` take a `FuncRef`, never a value                     |
| Interpreter | `Value` has `Pointer(usize)` but no function-pointer value; dispatch is `Id` vs `External`                    |
| Docs        | `doc/lale.md` FFI limitation: "Function pointers — Callbacks and function pointers require wrapper functions" |

**Implication:** "wrapper functions" is not a workaround for callbacks — it only means
"call a known function statically." There is currently no way to call any C API that
takes a function pointer.

#### 2.4 Language surface

> **Proposed syntax.** All code in this section is a design proposal — none of it exists in the
> current compiler, so these examples will not parse today.

A **function type** is written `fn (params) returns ret` and is usable wherever
`type_name` is allowed (variable, parameter, return type, type field). It is a type
annotation, not a statement — it appears after `as` or in a parameter/return list. It is
the type-level form of what `fn signature` declares at the definition level: both share
the same `fn` + parameter list + `returns` shape, so `pointer to` accepts a Lale `fn`, a
forward `fn signature`, or an `import fn signature` extern interchangeably.

```lale
// 1. Define a function, take its address, and call through a pointer.
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

var a as i32 = 10
var b as i32 = 20

// Explicit type — the compiler checks that `compare`'s signature matches.
var cb as fn (i32, i32) returns i32 = pointer to compare

// The type can also be inferred: `pointer to compare` has a well-defined type.
var cb2 = pointer to compare                // cb2 : fn (i32, i32) returns i32

var result as i32 = call cb(a, b)           // same result as compare(a, b)

// 2. A `fn signature` declares a function's name and type, not an addressable object.
//    `pointer to <name>` takes the *function's* address:
//    - `import fn signature` declares an external (C) function — address is the C symbol;
//    - a forward `fn signature` declares a function defined later — a forward reference.
import fn signature compare_extern(a as i32, b as i32) returns i32
fn signature compare_later(a as i32, b as i32) returns i32

var extern_cb as fn (i32, i32) returns i32 = pointer to compare_extern   // C symbol, link time
var forward_cb as fn (i32, i32) returns i32 = pointer to compare_later   // forward ref, at definition

// 3. Pass a function pointer as a parameter (the type appears in the parameter list).
fn apply(op as fn (i32, i32) returns i32, x as i32, y as i32) returns i32
    return call op(x, y)
end fn

var r2 as i32 = apply(pointer to compare, 30, 40)   // passes `compare` as the callback
```

Because `pointer to compare` has a well-defined type, `var cb2 = pointer to compare` infers
`fn (i32, i32) returns i32` — consistent with Lale's existing `var b = 5 as u32`. The explicit
`as` clause is needed only where inference cannot apply: parameter declarations, or a variable
assigned conditionally.

A `fn signature` itself has no address — it _declares_ a function's name and type. `pointer to
<name>` takes the address of the declared function: a C linker symbol for an extern, or a
forward reference (resolved when the body is defined) for a forward declaration. At the IR
level both lower to the same `FnAddr` instruction, differing only in whether the `FuncRef` is
`External(name)` or `Id(...)`.

The change is two new constructs plus one extension:

1. **Function type** — `fn (<params>) returns <ret>` in `type_name`; the type-level mirror
   of the existing `fn signature` declaration form.
2. **`pointer to` on functions** — the existing `pointer to <lvalue>` operator is extended
   to also accept a Lale `fn`, a forward `fn signature`, or an `import fn signature`
   extern, yielding the `fn (...)` type instead of the raw `pointer` type. No new keyword.
3. **Indirect call** — `call <expr>(<args>)`, where `<expr>` evaluates to a function
   pointer. `call` is a statement/expression keyword, not a function.

**Why a type, not a symbol-table hint.** This is the central design question, and it
deserves the same care here that was given to data pointers when Lale was designed. The
reasoning must be re-applied, not assumed. The status quo is no function pointers at all
(§2.3) — callbacks are statically-called wrappers — so this is genuinely new territory.

##### The data-pointer precedent

Lale's data pointers are deliberately untyped in the grammar:

```lale
var x as i32 = 42
var p as pointer = pointer to x        // p's type is `pointer` — no pointee type
```

What `p` points to is _not_ in the grammar. The compiler records it in the symbol table
(`pointer_to_type = "i32"`), but the one operation that needs that type — the dereference —
does **not** take it from there as its primary source. The dereference's result type comes
from the **use-site context** (the declared type of whatever receives the result):

```lale
var y as i32 = unsafe value at p                // the `i32` comes from `var y as i32`
```

The `unsafe` keyword marks the operation as unchecked — the pointer may be dangling,
misaligned, or point to a different type — but it does **not** re-assert a type; the context
supplies it. (`unsafe bitcast` is a _separate_ bit-reinterpretation operator: it loads the
pointer's actual pointee type and reinterprets the bits as a different type — e.g. reading
`f64` memory as `i64`. It is not what supplies the dereference type, and it is only needed
when the memory type differs from the context type.) The database `pointer_to_type` is only
a **fallback** for the rare dereference that has no contextual type, and it is absent, by
design, in many cases:

```lale
var q as pointer = 0 as pointer                 // raw: no known pointee
var r as pointer = p + (4 as u64)               // pointer arithmetic: pointee lost
var s as pointer = get_pointer()                // inter-procedural: pointee lost
```

All three still dereference fine, because the result type comes from the context, not from
the database. This is the load-bearing fact: **a data dereference needs only an _output_
type, and the context supplies it; the database hint is a fallback, never the sole source.**

This also keeps the design consistent with the single-source-of-truth principle. That
principle governs _durable_ facts declared in the source — a variable's type, name, linkage,
scope. `pointer_to_type` is a _flow-sensitive_ fact: valid at the point of `pointer to x`,
and liable to become stale within the same function after reassignment or a `ref` pass. It
is recorded in the database for convenience, but it is a hint, not an invariant — which is
precisely why the dereference reads the context, not it.

##### The question, restated

A function pointer is the same shape: an opaque address plus a _signature_ the compiler
needs at exactly one operation — `call`. So: can the signature live in the symbol table
(like `pointer_to_type`) and `pointer` be reused, with no function type in the grammar?

The answer depends on a single fact: **a dereference needs only an _output_ type (which the
context supplies), while a call needs an _input_ contract — the parameter types — that no
context supplies.** The proof below makes this precise; the designs that follow enumerate
where the signature can then live. All are worked through against one scenario:

```lale
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

fn apply(f as ???, x as i32) returns i32   // `???` is what changes per design
    return call f(x)                       // `f`'s signature is needed here
end fn

var result as i32 = apply(pointer to compare, 5)
```

##### The proof: why the signature must be in the type

The data-pointer precedent works because a dereference has **no typed inputs** — it needs
only an _output_ type, which the context supplies. A call is different, and that difference
is what the proof turns on.

**Step 1 — what each operation needs.**

```text
unsafe value at p unsafe bitcast     needs: the result type only        (no typed inputs)
call f(x)                         needs: f's parameter type(s)  AND  f's return type
```

**Step 2 — the return type is not the problem.** It can come from the use-site context,
exactly like a dereference's result type: inside a `returns i32` function, the expression
`call f(x)` has contextual type `i32`. So the return type alone does not force a function
type into the grammar.

**Step 3 — the parameter type(s) are the problem.** They are `f`'s _contract_, and they must
be checked **against** the arguments, not derived **from** them:

```lale
fn apply(f as ???, x as i32) returns i32
    return call f(x)        // is `x as i32` acceptable to `f`?
end fn
```

Whether `x as i32` is acceptable depends on whether `f` expects an `i32`, a `text`, or
something else. No use-site context can answer that: the context says what the call
_produces_, not what `f` _accepts_. This information is a property of `f`, not of the call
site.

**Step 4 — the database only records what the source declares.** It is the single source of
truth for what is in the source. For a local variable, the source declares the origin, so the
database can record it:

```lale
var cb as pointer = pointer to compare    // DB records cb.pointer_to_type = "fn(i32,i32)->i32"
```

But for a parameter, the source declares no signature at the definition site:

```lale
fn apply(f as pointer, x as i32) returns i32    // f's type is `pointer`; nothing more
```

`f.pointer_to_type` is therefore empty. The signature exists only at the call site
(`apply(pointer to compare, 5)`), and recovering it inside `apply` would require
inter-procedural propagation — analysis Lale deliberately does not perform, and which breaks
under separate compilation and FFI, where `apply` has no single caller.

**Step 5 — the asymmetry, stated precisely.** A dereference needs an _output_ type, which the
context supplies, so the database's per-symbol tracking is optional. A call needs an _input_
contract — the parameter types — which no context supplies, and the database cannot supply it
for a parameter because the source never declared it. Under the two constraints (the database
is the single source of truth, and there is no re-assertion), the signature has exactly one
place to live: **the declared type.**

**Consequence.** Handling function pointers "the same way as value pointers concerning
`unsafe`" cannot mean "opaque `pointer` + a context-supplied type", because the call's input
contract has no contextual source. The signature must be in the grammar so the database can
record it from the source — after which `unsafe` marks the unchecked operation symmetrically,
without ever re-asserting a type. Stated in the database's own terms: a pointer's pointee is
_flow-sensitive_ (valid only at its own scope), whereas a function's signature must be
_durable_ (it must survive value flow into parameters, returns, and fields). A flow-sensitive
hint cannot carry durability; only a declared type can.

##### Design A — safe `call`, signature in the type (structural)

```lale
fn apply(f as fn (i32) returns i32, x as i32) returns i32
    return call f(x)            // safe: `f`'s type carries the signature
end fn
```

The signature is a **type invariant**: it travels with the value through parameters,
returns, struct fields, and reassignment, and `call` is fully checked. This is the standard
systems-language design (C `int (*)(int)`, Rust `fn(i32) -> i32`, Zig `*const fn (i32) i32`).
It requires the `fn (...)` type in the grammar — the one addition this proposal makes.

##### Design B — `unsafe call`, signature re-supplied at the call site

The tempting analogue of the data-pointer decision — but the proof rules it out:

```lale
fn apply(f as pointer, x as i32) returns i32
    return unsafe call (f as fn (i32) returns i32)(x)   // signature supplied at the call
end fn
```

`f` stays an opaque `pointer`; the signature is written down at the `unsafe call` site. This
is the one design that looks _fully_ consistent with data pointers on the surface. But it
violates the single-source-of-truth principle: the signature is asserted at the point of use
rather than recorded from the source, and nothing stops it from disagreeing with the actual
function. Step 4 of the proof shows why there is no alternative — for a parameter declared
`as pointer`, the database genuinely has no signature to record. So this design **is not
viable under the constraint**; it is listed only to make the failure explicit.

##### Design C — flow-sensitive safe `call` (signature in the database only)

Keep `pointer` and track the signature in the database, but make `call` safe wherever the
origin is visible:

```lale
var cb as pointer = pointer to compare
var r as i32 = call cb(1, 2)          // safe: `cb`'s origin is visible
```

This is the design the database-as-single-source-of-truth suggests. It works for a named
local whose `pointer to f` origin is statically traceable — exactly the case Step 4 of the
proof says the database _can_ cover. It fails where callbacks are actually used: when the
pointer crosses a function boundary, the parameter's `pointer_to_type` is empty (Step 4), so
those sites fall back to re-supplying the signature (Design B) or go uncheckable. The primary
callback pattern (passing `f` into `apply`) is therefore the uncovered case. It is not a
coherent design on its own — it is the local fragment of a tracking scheme that the proof
shows cannot extend across a function boundary.

Storing the signature in the same `pointer_to_type` column as a data pointee type changes
nothing. A _local_ has exactly one definition site (`pointer to compare`), so the column can
be filled there. A _parameter_ has many call sites and no single definition site for its
pointee, so the column is empty at the declaration; filling it would require propagating from
call sites (inter-procedural analysis) or inferring the contract from the body's own `call`
(backwards — it would make every argument "correct" by definition).

##### Design D — a named function type (reuse `fn signature`)

Lale already stores signatures in the database via `fn signature`. That name could be used
as a _type_:

```lale
fn signature Comparator(a as i32, b as i32) returns i32   // named signature, in the DB

fn apply(f as Comparator, x as i32) returns i32
    return call f(x)            // safe: `Comparator`'s signature is looked up
end fn
```

The signature is stored in the database (the `fn signature` declaration) and referenced by
a name in the grammar. The first question is whether `Comparator` is _nominal_ or
_structural_:

- **Nominal** — a distinct type; only functions declared _as_ `Comparator` are assignable.
  This breaks the property callbacks rely on ("any function with the matching signature
  works"), so it does not fit the use case.
- **Structural** — `Comparator` is just a name for the shape `fn (i32, i32) returns i32`;
  any matching function is assignable. This is exactly what Design A spells inline, so
  `Comparator` is a _type alias_ for `fn (i32, i32) returns i32`.

**Can a normal function's name serve as the type instead?** A function definition already
records both the name and the signature in the database, so the name _could_ be used in type
position:

```lale
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

fn apply(f as compare, x as i32) returns i32   // `compare` as a type = its signature
    return call f(x)
end fn
```

This makes the point explicit. A function type is **inherently structural** — two functions
with the same signature are interchangeable at the ABI level — so `f as compare` means "any
function with `compare`'s signature", i.e. `fn (i32, i32) returns i32`. Using a function's
name as a type is therefore a _type alias_ (and it conflates the function _value_ with its
_type_), and it still cannot express a callback type for an FFI function with no Lale
definition — you would need a `fn signature` for that regardless.

So Design D is not an independent option: it is **Design A plus a naming mechanism**, and
that mechanism is a type alias — the one thing Lale's "no type aliases" decision
(`doc/ARCHITECTURE.md` §5.3) deliberately excludes. The alias-free spelling of "a function
with signature `(i32, i32) -> i32`" is exactly Design A.

**A compiler-synthesized name does not rescue it.** One might hope the compiler could mint a
unique name in the database for a `fn` definition that lacks a `fn signature` (e.g.
`timestamp - function name`) and store that as the pointer's type. This fails on three counts:

1. **It makes the type nominal.** A name unique to `compare` and a name unique to `compare2`
   are different types even though both are `(i32, i32) -> i32` — but callbacks require "any
   function with this signature is interchangeable." Unique-per-function names forbid that.
2. **It cannot name an FFI callback.** The primary use case is C interop (`qsort`, `signal`,
   `atexit`), whose callback types have no Lale function definition to synthesize a name from;
   the type must be written structurally regardless.
3. **The name adds no safety, and a timestamp breaks determinism.** What makes `call` safe is
   the signature — already in the database for every function — not a unique identifier. A
   timestamp is non-deterministic (breaking reproducible and incremental builds); a _stable_
   name would have to be derived from the signature, which is just the structural type again.

The signature is already the database's single source of truth. Design A does not move it out
of the database; it gives the signature a _type-position spelling_ (`fn (...)`), which the
proof showed is necessary. The type you write is literally the signature the database already
stores — so Design A and "the database is the single source of truth" are not in tension.

##### Design E — runtime-checked (fat) function pointer

Carry the signature with the value and check it at `call` time:

```lale
var cb as pointer = pointer to compare
call cb(1, 2)          // runtime checks cb's stored signature against (i32,i32)->i32
```

This avoids both the grammar type and the database by moving the signature into the _runtime
value_ (a fat pointer: address + signature). But that is not the database as the single source
of truth — it is a runtime value, and `call` becomes a runtime check rather than a compile
check: overhead, a non-64-bit `pointer` representation, and type errors surfacing as runtime
traps — against Lale's compile-time-checking and "no hidden control flow" principles. The
proof does not forbid it; the language's own principles do.

##### Comparison

| Design                    | Function type in grammar | `call`          | Signature survives value flow | Mismatch caught at |
| ------------------------- | ------------------------ | --------------- | ----------------------------- | ------------------ |
| A — structural `fn (...)` | yes                      | safe            | yes (in the type)             | compile time       |
| B — opaque `pointer`      | no                       | unsafe          | no (re-supplied)              | runtime            |
| C — DB-tracked local      | no                       | both            | no (falls back to B)          | mixed              |
| D — named `fn signature`  | yes (a name)             | safe            | yes (via the name)            | compile time       |
| E — fat/tagged pointer    | no                       | runtime-checked | yes (in the value)            | runtime            |

##### Conclusion

The proof narrows the field. Under the two constraints — the database is the single source
of truth, and there is no re-assertion — the signature must be a type invariant reachable
from the variable's declared type. That means it appears in the grammar:

- **Design A (structural)** — `fn (i32) returns i32` as a type. The signature is declared in
  the source, recorded faithfully by the database, and `call` is safe and type-checked. No
  naming, no aliasing — the shape _is_ the type.
- **Design D (named)** — a `fn signature` (or a normal function's name) used as a type. As
  shown above, this is Design A plus a type alias, which Lale's "no type aliases" excludes,
  so it is not a distinct option.

The other three fail outright: **B** needs re-supply, **C** needs inter-procedural database
tracking, and **E** moves the signature into the runtime value.

This proposal uses **Design A** — the standard, alias-free spelling — which keeps `call`
safe and needs only one small addition (`fn (...)`). Design D does not replace it: D
presupposes A's structural type and merely adds a name, which is a type-alias question
(`doc/ARCHITECTURE.md` §5.3) orthogonal to the function-pointer feature and decidable
separately. (A fourth direction — typed data pointers `ptr<i32>` so `pointer to` is
uniformly "typed pointer to the operand" — is orthogonal and is tracked in §2.12 (pointer typing).)

##### Design A everywhere

One might ask whether Design A should apply only at function boundaries, with the
database-tracking form (Design C) kept for the local case. The recommendation is **Design A
everywhere**, for three reasons:

1. **The local case is either degenerate or harder, not easier.** A function pointer assigned
   and called in the same scope without crossing a boundary is almost always better written
   as a direct call (`compare(1, 2)`). The genuinely local use — dynamic dispatch, where the
   pointer is reassigned across branches — is the one place Design C's flow tracking gets
   _harder_, because the database must merge the signatures of every branch and verify they
   agree. Design A handles both with one annotation.
2. **Two forms make `call` context-dependent — a safety footgun.** With Design C alongside
   Design A, `call cb(x)` is safe when `cb` is a local with a traceable origin and an error
   when `cb` is a parameter. The safety of the same expression would depend on where the
   pointer came from, which is the opposite of Lale's explicitness.
3. **The typed form is self-describing.** Design A's `fn (...)` is the standard,
   self-describing function-pointer type every systems language uses (`fn(i32) -> i32`,
   `func(int) int`, `int (*)(int)`). Design C's opaque-`pointer`-plus-database-tracking is
   not a type at all, which makes `call` context-dependent. Closures and lambdas are a
   non-goal (§2.2), so there is no later migration to design around — the typed form is
   simply the correct, complete representation.

So v1.0.0 ships Design A — the typed, non-capturing function pointer. Closures and lambdas are
**permanent non-goals**, not a later version (§2.2). `fn (...)` is therefore the
complete function-value type: a non-capturing function pointer that can be stored, passed,
returned, and called indirectly. There is no closure to layer on top, and none is planned.

#### 2.5 Grammar changes (sketch)

`src/grammar/lale.pest`:

```pest
// New keyword — statement-starting token registry gains:
kw_call = _{ "call" }

// Function type, first alternative in type_name:
fn_type = {
  kw_fn ~ os_ln ~ "(" ~ os_ln ~ (type_name ~ (os_ln ~ "," ~ os_ln ~ type_name)*)? ~ os_ln ~ ")" ~
  ms_ln ~ kw_returns ~ ms_ln ~ return_type
}
```

Placement notes to resolve during implementation:

- `kw_fn` is a silent rule (`_{ "fn" }`); reusing it inside the named `fn_type` rule is
  consistent with `fn_def`, which already does this.
- `pointer to` needs **no grammar change**: the existing `ptr_op` rule already parses an
  identifier operand (`UnaryOp::PointerTo`). Whether that operand is a function or an
  lvalue is resolved in semantic analysis and IR generation, not in the parser.

#### 2.6 AST changes

`src/ast/definitions.rs`:

- Reuse `Expr::Unary { op: UnaryOp::PointerTo, operand }` — no new AST node. Semantic
  analysis distinguishes a function operand (→ function pointer) from an lvalue operand
  (→ data pointer).
- Extend `FnCall` (or add a sibling `Expr::IndirectCall`) so the target may be an
  `Expr` rather than `Spanned<Vec<String>>`. A sibling is preferred to avoid weakening
  the existing `FnCall` invariant that a direct call is always name-resolved.
- Extend `TypeName` to represent the function type (params + return type).

#### 2.7 IR changes

`src/ir/types.rs`, `src/ir/instructions.rs`:

1. **New IR type** — a first-class function-pointer type, distinct from `IrType::Ptr`:

   ```rust
   IrType::Fn { params: Vec<IrType>, ret: Box<IrType> }
   ```

   It is pointer-sized (64-bit under the AAPCS64 internal ABI, `doc/ABI_SPECIFICATION.md`
   §2), but semantically a _code_ pointer, not a _data_ pointer. It must not unify with
   `IrType::Ptr`, and must not be dereferenceable via `value at`.

2. **New instruction — materialize a function address:**

   ```rust
   Instruction::FnAddr { dst: ValueId, func: FuncRef }
   ```

   `func` is `FuncRef::Id` (a Lale function) or `FuncRef::External(name)` (an import fn).
   The result is a `ValueId` of `IrType::Fn { .. }`. This is the exact analogue of
   `GlobalAddr` for functions — `pointer to <fn>` lowers to this instruction.

3. **New instruction — indirect call:**

   ```rust
   Instruction::CallIndirect { dst: ValueId, func_ptr: ValueId, args: Vec<ValueId>, source_* }
   ```

   `func_ptr` is a `ValueId` of `IrType::Fn { .. }`. `FuncRef` is left unchanged; the
   direct-call path continues to use `FuncRef` and the indirect path uses this new
   instruction, keeping both code paths simple.

#### 2.8 Interpreter changes

`src/interpreter.rs`:

- Add `Value::FnPtr` carrying the function identity. Two sub-forms:
  - internal — a `FuncId`;
  - external — the extern `String` name plus its signature (for callback dispatch).
- Maintain a **function-pointer registry** so `FnAddr` → `Value::FnPtr` and
  `CallIndirect` can resolve `Value::FnPtr` back to the function to execute. This is the
  interpreter analogue of a native code address; the AOT backend skips the registry and
  uses real addresses.
- `CallIndirect` dispatch: resolve `func_ptr`, check the signature against the call
  site's expected `IrType::Fn`, then execute as today's `Call` path does.

#### 2.9 AOT lowering

- `FnAddr` lowers to the function's symbol address (or the extern's C symbol).
- `CallIndirect` lowers to an indirect call through the pointer.
- No relooper changes required; both are leaf instructions in the existing block CFG.

#### 2.10 FFI interaction — the callback ABI boundary

This is the one genuinely hard part of the feature, and it must be solved explicitly.

- **Internal Lale→Lale** calls use the private AAPCS64-based ABI (`doc/ABI_SPECIFICATION.md`
  §2).
- **The FFI boundary** uses the platform C ABI (`doc/ABI_SPECIFICATION.md` §4).

A Lale function whose address is passed to C will be _invoked by C_, so a C-ABI thunk must
be generated around it. **Decision: use the thunk model.** A Lale function is always
compiled to the private Lale ABI; when its address is taken for C, the AOT backend emits a
C-ABI trampoline that adapts between the two ABIs. This keeps the Lale ABI independent of C
and avoids making a function's ABI depend on how it happens to be used. It also generalizes
to other ABIs later. This means:

1. The AOT backend emits C-ABI trampolines for address-taken functions (the Lale body is
   never recompiled to a different ABI).
2. The interpreter can only emulate this for a **fixed allowlist** of callback-taking
   externs (the same `call_extern` single-dispatch pattern in `doc/ABI_SPECIFICATION.md`
   §4). Candidate first externs: `qsort`, `signal`/`sigaction` (POSIX), `atexit`. Full
   generality is an AOT-only capability. This closed-allowlist problem applies to the OS
   boundary as a whole — see `roadmap.md` §3.8 (the 2.0.0 freestanding tier).
3. `import fn` parameter types gain the `fn (...)` type so an extern can be _declared_ as
   taking a callback. The interpreter rejects any callback-taking extern it does not
   explicitly emulate (per the "fail explicitly, no silent fallback" rule in `AGENTS.md`).

#### 2.11 Memory safety / escape rule

No new hazard. A function address does not point at a stack frame, so:

- The existing per-function escape rule ("pointer to a local must not escape") is
  unaffected — it governs data pointers to locals, not code pointers.
- Because there are **no closures**, a `pointer to <fn>` value is always safe to store
  globally and pass anywhere. This is the key reason the proposal forbids capture.

#### 2.12 Decisions and open questions

Three points are **decided for 1.0.0**:

1. **`call` keyword.** Indirect calls use the explicit `call cb(args)` form. The bare
   `cb(args)` spelling is rejected — it risks ambiguity with a method call and hides the
   indirect call behind syntax that reads like a direct call.
2. **Units in the function type.** `fn (f64 in <m>) returns f64 in <s>` **does** encode
   units, exactly as a parameter or return type would anywhere else. A function pointer
   must not become a hole in the unit system. This is consistent with the **unit
   inference** Lale already performs through functions: a body written with no unit
   annotation (`fn square(x as f64) returns f64`) already accepts any unit and infers
   the parameter and return unit from context — `square(5.0 <m>)` yields `<m²>`. What
   remains deferred is **numeric-type generics** (writing one body that serves `f32`,
   `f64`, and `i32` alike) and explicit type/unit parameters, see [T-025].
3. **Function pointers are the only typed pointer.** `pointer to f` yields the typed
   `fn (...)` _code_ pointer — `call` needs the signature to type-check, and the opaque
   `pointer` type carries none. Data pointers remain the raw `pointer` type; the typed
   data pointer (`ptr<i32>`) is **not** adopted. This is the one deliberate exception to
   ARCHITECTURE §5.14 "raw pointers only", documented there and in `doc/lale.md`.

Both formerly open points are **resolved in the implementation** (December 2026):

1. **Extern parameter types** — `import fn signature` accepts a `fn (...)`
   parameter and the IR extern carries the `IrType::Fn` type. The interpreter
   rejects callback-taking externs it does not emulate instead of silently
   accepting them.
2. **Overload interaction** — `pointer to f` resolves an overloaded `f` from the
   expected function type; an untyped ambiguous target is a compile-time error
   listing the candidates.

One follow-up remains: a non-import `fn signature` forward declaration is not
registered, so `pointer to <forward signature>` requires the definition to
precede the address-of expression.

---

### [T-024] `event` / `handle` audit and recommendation

#### 5.1 What `event` / `handle` is today

`event`/`handle` is a **declarative, top-level software-event** model. Lale deliberately
does **not** grow a family of `on …` keywords (`on error`, `on signal`, `on event`), for two
reasons:

- **`on` blurs the meaning of `when`.** `when` answers "is this condition true now?",
  whereas a reaction to something happening is a different, more implicit concept.
- **`on …` handlers would want to live inside functions**, which forces closure/capture/
  scope semantics that conflict with Lale's two-scope rule (global + function-local).

Instead, event handling uses a dedicated **noun** (the event declaration) and **verb** (the
handler), both **top-level only** — never inside a function:

```lale
event ButtonClicked          // declaration (shape)
    button as Button
end event

handle ButtonClicked         // reaction (top-level only)
    write "clicked"
end handle
```

An event can carry parameters, and the handler dispatches on them — here, which mouse
button was clicked, and where:

```lale
enum MouseButton Left Right Middle end enum

event MouseClick
    button as MouseButton     // Left, Right, or Middle
    x as i32
    y as i32
end event

handle MouseClick as click    // `click` names the received event (access syntax: sketch)
    switch click.button
        case Left:
            write "left click at ({click.x}, {click.y})"
        case Right:
            write "right click at ({click.x}, {click.y})"
        case Middle:
            write "middle click at ({click.x}, {click.y})"
        default:
            write "other click"
    end switch
end handle
```

(`handle … as click` and the field access are a sketch — how a top-level handler receives
its event value is one of the open design questions below.)

- `event` declares a typed event shape; `handle` registers a top-level, void-returning
  reaction.
- Handlers are **top-level only**, so there is no closure over a local scope — they behave
  like ordinary entry points.
- Candidate extensions include `handle <signal>` (OS signal), `handle <error>`, and
  `emit <Event>` (the future signal source that triggers `handle` blocks).
- The existing `on exit` statement is unchanged and is **not** part of this vocabulary — it
  remains a minimal single-statement deferral.

##### Open design questions (blockers)

- **Runtime model.** A signal/message source implies a scheduler or OS hook — a major
  runtime addition at odds with the current pure-interpreter + no-std hook model.
- **Top-level handler invocation.** How and when top-level `handle` blocks are registered
  and invoked must be defined.
- **Portability/no-std.** POSIX signals differ on Windows and are unavailable in no-std.
- **`emit` data.** Whether events carry payloads, and how they are typed and validated, is
  unresolved.

#### 5.2 Three distinct concepts (do not conflate)

| Concept             | Source                            | Mechanism                      | What it needs                                  |
| ------------------- | --------------------------------- | ------------------------------ | ---------------------------------------------- |
| Software events     | Declared in Lale, emitted by Lale | Runtime registry + dispatch    | A scheduler/message source (runtime model)     |
| OS signals          | POSIX `signal` / Windows CRT      | OS callback + function pointer | 1.0.0 function pointers + 1.0.0 signal library |
| Hardware interrupts | Peripheral / vector table         | ISR ABI + linkage              | 1.0.0 AOT + 6.0.0 ISR declaration              |

The TODO already separates hardware interrupts from `handle`. This document extends the
same separation to OS signals: **signals are an FFI/function-pointer concern, not an
`event`/`handle` concern.**

#### 5.3 Interaction with function pointers

Function pointers do **not** obsolete `event`/`handle`, but they change its economics:

- **Before 1.0.0 function pointers** — `handle` was the _only_ way to talk about "register a
  reaction," so the temptation was to overload it with signals and errors.
- **After 1.0.0 function pointers** — "register a reaction to an OS signal" is just "pass
  `pointer to my_handler` to `signal(...)`." It no longer needs a new `handle <signal>`
  syntax, and it no longer needs the scheduler/runtime-model blocker, because the OS is the
  scheduler.

The `handle <signal>` candidate extension should be **re-expressed as a stdlib function
built on 1.0.0 function pointers + the open extern model**, e.g.:

```lale
import fn signature signal(sig as i32, handler as fn (i32) returns nothing) returns pointer

fn on_sigint(sig as i32) returns nothing
    // handler body
end fn

// register the callback
signal(2, pointer to on_sigint)   // 2 == SIGINT on POSIX
```

This resolves the two hard blockers described above — the runtime model and the
portability/no-std question — by delegating both to the platform, the same way the
existing FFI boundary already delegates `open`/`read`/`write` to POSIX/Windows.

#### 5.4 Recommendation

1. **Keep `event`/`handle`** as the declarative surface for _Lale-emitted_ software
   events. Do not expand it to OS signals or hardware interrupts.
2. **Drop `handle <signal>`** as a language construct; deliver OS signals as a 1.0.0
   stdlib layer over 1.0.0 function pointers (with `#if #posix` / `#if #windows` gating,
   mirroring `stdlib/src/file_io_posix.lale` and `file_io_windows.lale`).
3. **Keep `interrupt`/`isr`** as a distinct language declaration (6.0.0), per the existing
   TODO direction — it is a calling-convention/linkage concern, not an event.
4. **Defer `handle <error>`** until the error-stack model (`doc/ARCHITECTURE.md` §5.18)
   is finalised; it is orthogonal to this document.

The net effect: three concepts, three mechanisms, no overloaded `handle`.

#### 5.5 Hardware interrupts — direction and constraints

GPIO/timer/UART interrupts on microcontrollers are **not** folded into the `event`/`handle`
model. Software events and hardware interrupts differ enough that unifying them would
overload `handle` with two conflicting contracts:

|                        | `event` / `handle` (software)       | Hardware interrupt                        |
| ---------------------- | ----------------------------------- | ----------------------------------------- |
| **Source**             | Declared in Lale, emitted by Lale   | Hardware peripheral / CPU vector table    |
| **Data**               | Lale-typed payload                  | CPU registers, volatile MMIO, no heap     |
| **Calling convention** | Ordinary void-returning entry point | Special ABI (save/restore, `reti`/`iret`) |
| **Constraints**        | May call functions, allocate, block | Must not allocate, block, or call FFI     |
| **Portability**        | Language-level, portable            | CPU + SDK specific                        |

Mainstream systems languages treat ISRs as a _calling-convention / linkage_ concern (Rust's
`#[interrupt]`, Zig's `interrupt` callconv, C's `__attribute__((interrupt))`), not as an
event abstraction.

**Direction.** Introduce a distinct `interrupt` (or `isr`) declaration, constrained to
ISR-safe operations and tied to the AOT backend + a platform/SDK layer (`roadmap.md` §3.7):

```lale
interrupt gpio_pin_5
    // ISR-safe body only
end interrupt
```

**Dependencies:** the freestanding/no-libc and layout tiers (2.0.0) plus the AOT backend
(1.0.0). Landed in 6.0.0 (`roadmap.md` §3.7).

---

### [T-025] Generics — open design questions

**Promoted to Version 3.0.0 (`roadmap.md` §3.4).** Generics is now a 3.0.0 commitment, not a
deferred candidate; the deliverable and exit criteria are in `roadmap.md` §3.4. The open
design questions below remain.

Lale has no generic types or functions. A routine must be written for a specific numeric
type, so `sqrt`-style code is duplicated for `f32`, `f64`. Function-name overloading (as in
C++) is only a mitigation, not a fix: call sites can share one name, but each type still
needs its own implementation — only generics let the body be written once. For a scientific
language this is the most visible expressiveness gap. It is also the linchpin for the
standard-library data-structure layer (see [T-029]): every general-purpose
container (`List<T>`, `HashMap<K,V>`, `Set<T>`) is gated on this feature.

**Open design questions**

- **Syntax.** Angle brackets (`T`) versus Lale's existing `as` / `in` vocabulary.
- **Unit polymorphism.** How a type parameter constrains the unit of its value
  (`f64 in <m>` vs. `f64 in <s>`).
- **Monomorphization vs. runtime dispatch**, and interaction with the SQLite symbol table
  and AOT backend.

### [T-026] Refinement types

Refinement types would let a type carry a value-range constraint (e.g. `i32<0..99>`), moving
safety from "it is an integer" to "it is a value that makes sense for this logic". An
out-of-range assignment or arithmetic result would trap (or be rejected at compile time when
statically known).

**Open design questions**

- **Syntax.** `int<0..99>` vs. Lale's existing `as` / `in` vocabulary.
- **Static vs. runtime checking**, and how a range interacts with overflow trapping and unit
  analysis.
- **Interaction with arrays and indexing** (e.g. a range-typed index).

### [T-027] Multilingual frontends (Mehrsprachigkeit)

Englisch als Zugangshürde und Mehrsprachigkeit in Lale:

Englisch ist beim Programmieren nicht für alle Nutzer gleichermaßen eine Hürde, kann aber insbesondere für Anfänger und Menschen mit geringeren Englischkenntnissen zusätzliche kognitive Belastung erzeugen. Eine Studie von Guo mit 840 Antworten aus 86 Ländern und 74 Muttersprachen zeigte Barrieren beim Lesen von Lernmaterialien, bei technischer Kommunikation sowie beim Lesen und Schreiben von Code. ([DBLP][1]) Eine neuere Studie von Mason und Seton mit 27 Programmieranfängern fand zudem eine höhere intrinsische kognitive Belastung bei Teilnehmern mit Englisch als zusätzlicher Sprache und Hinweise auf anhaltende Schwierigkeiten bei der Erkennung englischer Programmierschlüsselwörter. ([MDPI][2])

Auch Untersuchungen mit bilingualem Programmieren weisen in diese Richtung. Eine Studie von Tshukudu et al. mit 285 Schülerinnen und Schülern an 18 Schulen in Botswana verglich eine englischsprachige mit einer bilingualen Version von Hedy in Setswana und Englisch und untersuchte dabei unter anderem Programmierverhalten, Motivation, Selbstvertrauen und Zugehörigkeitsgefühl. Die bilinguale Gruppe bearbeitete mehr Übungen und berichtete einen höheren Komfort; in den Gesamteinstellungen zeigten sich dagegen keine signifikanten Unterschiede. ([Vrije Universiteit Amsterdam][3])

Mehrsprachigkeit betrifft dabei weit mehr als die Übersetzung einzelner Schlüsselwörter. Swidan und Hermans beschreiben zwölf verschiedene Aspekte, die bei der Lokalisierung einer Programmiersprache berücksichtigt werden können – von Schlüsselwörtern über Zahlen bis hin zur Wortstellung. ([Open Universiteit research portal][4])

Lale bietet hierfür bereits eine interessante technische Grundlage. Bezeichner können Unicode verwenden, sodass beispielsweise deutsche technische Begriffe direkt im Quelltext verwendet werden können. Die mathematisch-technische Notation ist weitgehend sprachunabhängig. Entscheidend ist jedoch die Architektur: Der semantische AST beschreibt die Bedeutung eines Programms unabhängig von den verwendeten Schlüsselwörtern. Lale speichert außerdem Kommentare, Inline-Dokumentation, Gruppierungen und genaue Quellpositionen. Zusammen mit den vorhandenen Tokeninformationen bietet dies eine gute Grundlage, verschiedene sprachliche Oberflächen auf denselben semantischen Compiler-Kern abzubilden.

Damit wäre beispielsweise ein englischer und ein deutscher Quelltext möglich, die zu derselben AST- und IR-Repräsentation führen. Für Schlüsselwörter und Oberflächensyntax wäre eine solche Übersetzung **semantisch verlustfrei**; eine darüber hinausgehende textgetreue Rekonstruktion erfordert zusätzlich Kommentare und Tokeninformationen. Tiefer greifende Aspekte, etwa Zahlenschreibweisen, Wortstellung oder Fehlermeldungen, verlangen dagegen sprachspezifische Arbeit und ergeben sich nicht allein aus der Architektur.

Mehrsprachigkeit ist damit weniger eine Frage, mehrere Compiler zu entwickeln, sondern eine mögliche Erweiterung einer bereits sprachunabhängig aufgebauten Compilerarchitektur.

[1]: https://dblp.org/rec/conf/chi/Guo18 "Philip J. Guo, Non-Native English Speakers Learning Computer Programming: Barriers, Desires, and Design Opportunities. CHI 2018. doi:10.1145/3173574.3173970"
[2]: https://www.mdpi.com/2227-7102/16/4/657 "Raina Mason, Carolyn Seton, The Hidden Burden of Keywords: Cognitive Load and Language Differences in Novice Python Programming. Education Sciences 16(4):657, 2026. doi:10.3390/educsci16040657"
[3]: https://research.vu.nl/en/publications/bilingual-programming-a-study-of-student-attitudes-and-experience/ "Ethel Tshukudu, Emma Dodoo, Felienne Hermans, Monkgogi Mudongo, Bilingual Programming: A Study of Student Attitudes and Experiences in the African context. Koli Calling 2024. doi:10.1145/3699538.3699561"
[4]: https://research.ou.nl/en/publications/a-framework-for-the-localization-of-programming-languages/ "Alaaeddin Swidan, Felienne Hermans, A Framework for the Localization of Programming Languages. SPLASH-E 2023. doi:10.1145/3622780.3623645"

### [T-028] Project manifest / build configuration

The module design keeps a single source file runnable without a manifest
(`doc/ARCHITECTURE.md` §4.6): dependencies are declared in `use` statements, and
`hub` (planned for version 2.0.0) pins versions in source, so no lockfile is required for reproducibility. A future
_optional_ manifest/project file would add project-level build configuration — entry points,
targets, feature flags, dev-dependencies, and dependency overrides — once larger projects and
`hub` dependencies make it worthwhile. **Tentative target: 3.0.0.** Not on any feature's
critical path.

---

### [T-029] Standard library data structures

A dependency-ordered outlook of the data-structure layer. None of these are 1.0.0 commitments;
the list exists to plan ordering of post-1.0.0 work. The order is by **leverage** — how much
downstream work a feature unblocks relative to what it itself requires — which also tracks the
dependency graph.

The single highest-leverage item is generics (`roadmap.md` §3.4, version 3.0.0): it decides whether the post-1.0.0 stdlib
ships a handful of generic containers or a combinatorial set of hand-specialized ones. Every
_general_ container below is gated on it; the _concrete_ (`text`-keyed) forms are not.

```mermaid
graph TD
    GEN["Generics (monomorphization)"] -. enables .-> LIST
    GEN -. enables .-> HMAP
    GEN -. enables .-> SSET

    ALLOC["allocate/release + memcpy/memset (today)"] --> LIST
    CMP["Arrays + comparison ops (today)"] --> SORT

    SORT --> BSEARCH
    LIST --> STACKQ["Stack / Queue / Deque"]
    LIST --> SBUILD["String builder"]
    LIST --> HASHFN["Hash function (FNV-1a / SipHash)"]
    LIST --> PQ["Priority queue (binary heap)"]
    LIST --> GRAPH["Graph / tree adjacency"]

    HASHFN --> SMAP["StringMap (text keys)"]
    HASHFN --> HMAP["HashMap of K,V"]
    BSEARCH --> SSET["Sorted set / map"]
    LIST --> SSET

    HMAP --> GRAPH
    SMAP --> GRAPH
```

Solid edges are hard dependencies; dotted edges are "generalizes into a generic type".

| #   | Feature                                         | Depends on                                            | Unlocks                                                                                        | Needs generics?            |
| --- | ----------------------------------------------- | ----------------------------------------------------- | ---------------------------------------------------------------------------------------------- | -------------------------- |
| 0   | **Generics (monomorphization)**                 | symbol table + AOT lowering ([T-025])                 | all generic containers below; removes the specialization blow-up                               | — (it _is_ the enabler)    |
| 1   | **Sort** (comparison sort on arrays)            | arrays + existing comparison ops                      | binary search, dedup, quantiles/statistics, ordered collections                                | No                         |
| 2   | **Binary search** (`lower_bound`/`upper_bound`) | sort                                                  | ordered-key lookup, range queries, sorted set/map                                              | No                         |
| 3   | **Growable array** (`List<T>` / dynamic buffer) | `allocate`/`release` + `memcpy`/`memset`              | stack, queue, deque, string builder, hash buckets, adjacency lists, buffers                    | General: yes; POD-only: no |
| 4   | **Stack / Queue / Deque**                       | growable array                                        | BFS/DFS, parsing, expression evaluation, worklist/scheduling                                   | General: yes               |
| 5   | **String builder** (mutable `text` assembly)    | growable array + `text` copy/release                  | efficient serialization, formatting, code generation                                           | No (`text` is concrete)    |
| 6   | **Hash function** (FNV-1a / SipHash)            | nothing (pure function)                               | hash set/map                                                                                   | No                         |
| 7   | **`StringMap` / `StringSet`** (text-keyed)      | growable array + hash fn + `text` deep-copy on insert | runtime config, word counts, symbol tables, interning — the highest-value _concrete_ container | No                         |
| 8   | **`HashMap<K,V>` / `HashSet<K>`** (general)     | growable array + hash fn + equality                   | arbitrary-key caches, memoization, dedup, graph adjacency                                      | **Yes**                    |
| 9   | **Sorted set / sorted map**                     | sort + binary search + growable array                 | deterministic iteration, range queries, ordered keys                                           | General: yes               |
| 10  | **Priority queue** (binary heap)                | growable array + comparison                           | Dijkstra, event-driven simulation, scheduling                                                  | General: yes               |
| 11  | **Graph / tree adjacency**                      | growable array + map                                  | mesh/graph algorithms, dependency resolution, reachability                                     | General: yes               |

**Why the order.** Sort and binary search (1–2) are pure functions needing no new type and no
generics, yet they unlock the most for the scientific audience. The growable array (3) is the
fork: a general `List<T>` needs generics, while a POD-only byte buffer does not. `StringMap`
(7) ships before general `HashMap` (8) because `text` is a known, concrete type. General
`HashMap<K,V>` (8) is the last high-value generic — it is a symptom of generics, not an
independent feature.

**Lale-specific caveat.** Even `StringMap` is non-trivial: keys must be _owned_ deep copies on
insert/resize and freed correctly on erase/clear — the discipline the compiler currently
performs silently for named `text` variables. A type-erased container (raw byte buffer + element
size) can only safely hold fixed-size POD types, because it cannot know how to deep-copy a
`text` or a struct. This is why generics (monomorphization) — which generates per-type copy
logic — matters more in Lale than in languages with trivial copy semantics.

**Open design questions**

- **Where the layer lives.** Data structures are pure data transformation and belong in the
  stdlib, not the grammar (per the "Language over Library" principle). Whether they form a
  `collections` module or fold into `core`/`std` is unresolved.
- **Explicit lifetime.** How `allocate`/`release` pairing surfaces to users of a dynamic
  container (`on exit release`, a `release`-on-scope-exit convention, or a `T?`-based
  ownership return) without reintroducing hidden allocation.
- **Copy semantics.** Whether generic containers require monomorphization to generate correct
  deep-copy logic, or ship first in a POD-only form with generic support deferred.
- **Ordered vs. hashed.** Whether sorted collections (deterministic, range queries) should
  outrank hashed ones for Lale's numerical/engineering audience.

---

### [T-030] Roadmap feasibility / design-decision map

This section checks each roadmap deliverable against the design decisions already
documented in `doc/ARCHITECTURE.md` and `doc/lale.md`, and records where those decisions
help, hinder, or must be amended for the roadmap to be feasible.

#### Consistency of individual items

| Roadmap item                                 | ARCHITECTURE decision                      | Verdict                                  | Feasibility impact                                                                                                              |
| -------------------------------------------- | ------------------------------------------ | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `roadmap.md` §2 row 15 `const`/immutability  | §5.2 (no `const`, SSA infers)              | ✅ Fixed (relabelled "rejected")         | Docs-only; but masks a real 5.0.0 risk — no static data-race protection.                                                        |
| `roadmap.md` §3.3 item 8 read-only reference | §5.2 + §5.14d                              | ✅ Consistent                            | Enabler — inference fits SSA; §5.14d's warning already concedes the "ref is mutable" gap.                                       |
| `roadmap.md` §2 row 13 type aliases          | §5.3 ("will never change")                 | ✅ Fixed (relabelled "rejected")         | Ergonomic tax on 3.0.0 + 4.0.0; not a blocker.                                                                                  |
| `roadmap.md` §3.3 item 5 `volatile`          | §5.4 (via import/export, already done)     | ✅ Fixed (retitled "fixed-address MMIO") | Net enabler — real 2.0.0 work shrinks to fixed-address placement.                                                               |
| `roadmap.md` §2 row 14 arrays/views          | §5.14 (raw pointers only) + new `ref of T` | ✅ Amended                               | `ref of T` is a second typed-pointer exception (like `fn (...)`); dynamic arrays are 1.0.0 fat pointers; ranged views deferred. |
| [T-023] §2.12 typed-vs-raw pointer           | §5.14 (single pointer primitive)           | ✅ Decided — §5.14 amended               | The typed `fn (...)` code-pointer exception is now documented in §5.14.                                                         |

#### Full design-decision → feasibility map

| Design decision (ARCHITECTURE)     | Affects             | Impact                   | Why                                                                                                                                                              |
| ---------------------------------- | ------------------- | ------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| §5.14 single `pointer` primitive   | 1.0.0               | Decided (§5.14 amended)  | `fn (...)` is a typed code pointer, and `ref of T` is a typed data reference — the two exceptions to the single-`pointer` primitive are now documented in §5.14. |
| §5.14 "8 bytes on all platforms"   | 2.0.0, 6.0.0        | Requires amendment       | False on 32-bit MCUs (4-byte pointers); `usize`/`isize` (2.0.0) is the first step.                                                                               |
| §5.14 raw-pointer opacity          | 3.0.0               | Enabler                  | The compiler cannot deep-copy an unknown pointee, so generics must monomorphize — already the plan.                                                              |
| §5.14 raw pointers + manual memory | 4.0.0               | Major unstated risk      | The compiler's AST/symbol tables would be manually managed, with no borrow checker.                                                                              |
| §5.14 no aliasing model            | 5.0.0               | Major unresolved         | No general static aliasing/ownership system capable of proving data-race freedom.                                                                                |
| §5.2 no `const`/mutability         | 2.0.0, 4.0.0, 5.0.0 | Mixed                    | Read-only ref fits; self-hosting neutral; concurrency loses race protection.                                                                                     |
| §5.3 no type aliases               | 3.0.0, 4.0.0        | Ergonomic cost           | Structural types everywhere; verbose for generic instantiation and compiler code.                                                                                |
| §5.4 volatile via import/export    | 2.0.0, 6.0.0        | Enabler                  | Volatile already implemented; only fixed-address placement remains.                                                                                              |
| §5.14d copy/`ref` by value         | 2.0.0, 4.0.0        | Minor                    | Read-only ref builds on it; deep-copy aggregate params (now including dynamic arrays) are a perf hazard in hot paths.                                            |
| §5.14a/b/c `text` compiler-managed | 3.0.0, 4.0.0        | Enabler                  | Managed strings remove a large chunk of manual memory work from a self-hosted compiler.                                                                          |
| §5.11/§5.17/§5.18 no exceptions    | 4.0.0, 6.0.0        | Mixed                    | Verbose for 4.0.0; deterministic (no unwinding) is an enabler for 6.0.0 embedded.                                                                                |
| §5.25 overflow traps by default    | 6.0.0               | Minor                    | Checked arithmetic in ISRs is a concern; `--unchecked-overflow` is the escape hatch.                                                                             |
| §4.5.2 `ThreadLocal` storage class | 5.0.0               | Enabler                  | The type system already reserves it; concurrency just fills it in.                                                                                               |
| §4.5.8 SQLite-backed symbol table  | 4.0.0               | Decided — link to SQLite | The self-hosted compiler links to the SQLite C library via FFI, as the Rust crate does — no in-memory replacement.                                               |

#### Synthesis

**Versions 1.0.0–3.0.0 — feasible, with two settled decisions to amend:**

- **1.0.0** (function pointers + dynamic arrays) — the typed `fn (...)` code pointer and the typed
  `ref of T` data reference are two exceptions to §5.14's "single pointer primitive", both decided
  and documented (§5.14, [T-023] §2.12, `doc/proposals/LDP-0003-dynamic-arrays-and-views.md`).
- **2.0.0** (`usize`) and **6.0.0** (embedded) — still open: revise §5.14's "8 bytes on all
  platforms".

These are revisions to documentation/scope, not blockers — but the second must still be
made deliberately, not implicitly.

**Version 4.0.0 (self-hosting) — higher risk than the roadmap states.** Two unaddressed
feasibility costs:

1. The Lale compiler's own data structures would be raw-pointer + manual-memory, with no
   borrow checker (§5.14). The `text` type (§5.14b/c) helps strings, but AST/symbol-table
   memory is manual.
2. The SQLite symbol-table dependency is decided: the self-hosted compiler links to the
   SQLite C library via FFI (as the Rust crate does), rather than reimplementing it in Lale.

**Version 5.0.0 (concurrency) — the highest-risk item, and a genuine design fork.** §5.2
(no `const`/`mut`) + §5.14 (no aliasing model) together mean Lale cannot prevent data
races the way Rust does. The roadmap's exit criterion ("atomics with defined ordering")
implicitly commits to C-style unsafe concurrency, but it never states that as a decision.
Safe concurrency would require revisiting §5.2/§5.14 (a breaking philosophy change);
unsafe concurrency is consistent with them but must be declared as such.

**Net assessment.** The roadmap is broadly feasible against the existing design
principles, with three genuine pressure points — the 1.0.0 function-pointer exception is now
decided and documented, 2.0.0/6.0.0 still need the pointer-width amendment, 4.0.0 understates the
manual-memory-safety cost of self-hosting, and 5.0.0 has an unresolved safe-vs-unsafe
concurrency decision that the design principles currently force toward "unsafe."
Everything else is either neutral or a net enabler (notably §5.4's volatile and §5.14b's
managed `text`).

---

### [T-031] Open roadmap decisions

The following decisions are open and gate parts of the roadmap. Each records the question
it answers and the trade-off involved.

1. **Typed function pointers vs. §5.14 "raw pointers only" (Version 1.0.0) — ✅ Decided.**
   The function-pointer design ([T-023]) introduces a typed `fn (...)` code pointer, an exception
   to ARCHITECTURE §5.14's "single `pointer` primitive". **Accepted**: a code pointer is not
   a data pointer, and [T-023] §2.7 already keeps `IrType::Fn` distinct from `IrType::Ptr`. The
   exception is documented in ARCHITECTURE §5.14, `doc/lale.md` (Pointers), and [T-023] §2.12.

2. **Pointer width: "8 bytes on all platforms" vs. 32-bit targets (Versions 2.0.0, 6.0.0).**
   ARCHITECTURE §5.14 states pointers are "fixed at 8 bytes on all platforms", which is
   false for the 32-bit reference MCU (6.0.0). `usize`/`isize` (2.0.0) is the first step. Decide
   whether to revise §5.14 to target-width pointers. Recommended: yes.

3. **Concurrency safety model (Version 5.0.0).** §5.2 (no `const`/mutability) and §5.14 (no
   aliasing model) mean Lale cannot statically prevent data races. Decide between (a)
   C-style "unsafe by default" concurrency — consistent with the existing decisions, or (b)
   a static race-safety model — which requires revisiting §5.2/§5.14 and is a breaking
   philosophy change.

4. **Self-hosting memory model and symbol table (Version 4.0.0).** A Lale-written compiler
   must manage AST/symbol-table memory with raw pointers and manual `allocate`/`release`
   (no borrow checker). **(b) Symbol table — ✅ Decided**: the self-hosted compiler links to
   the SQLite C library through a Lale FFI binding, exactly as the Rust crate does — no
   in-memory replacement. **(a) Memory model — open**: whether to accept manual memory
   management for the self-hosted compiler (C-style).

5. **`use` (source) vs `import fn` (FFI) (Version 1.0.0).** The `use … from …` syntax imports
   Lale source modules, while `import fn` declares C foreign-function-interface symbols.
   Decide whether `import fn` stays a separate, versionless mechanism or is unified with the
   origin syntax.

6. **`std` on-disk layout (Version 1.0.0).** Decide how `std.<path>` maps onto the installed
   standard library, reconciled with the existing stdlib import mechanism.

7. **Re-export semantics.** Decide whether `use all` pulls re-exported symbols, and whether
   re-export exists at all.

---

### [T-032] Language-surface clarity (grammar review)

A grammar review from the language user's perspective surfaced a set of behaviors that are
implemented and work, but whose _contract_ is not yet clear enough to freeze for 1.0.0. Each
is a named 1.0.0 clarification — not a missing feature, but a decision or a documentation
obligation that must be resolved so a user's mental model matches the compiler's behavior:

| #   | Open point                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Kind        | What's needed before 1.0.0                                                                                                                       |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | `not a and b` means `not (a and b)` in a condition but `(not a) and b` in an expression                                                                                                                                                                                                                                                                                                                                                                             | semantic    | Unify the two `not` mechanisms or document the difference                                                                                        |
| 2   | `->` (paths/enum variants) vs `.` (fields) — the boundary is undocumented                                                                                                                                                                                                                                                                                                                                                                                           | syntax/docs | ✅ Resolved: `.` is now the single separator (see ARCHITECTURE.md §5.28)                                                                         |
| 3   | ~~`[i32]` parses but is undocumented; `i32[]` is rejected~~                                                                                                                                                                                                                                                                                                                                                                                                         | syntax/docs | ✅ Resolved: both bracketed spellings were removed with the array implementation (LDP-0003 §4.2.15); `array of T` is the only form               |
| 4   | `x[i].field` can be read but not assigned                                                                                                                                                                                                                                                                                                                                                                                                                           | syntax      | Extend assignment targets to match expression postfix                                                                                            |
| 5   | Eight branching constructs; `when` has three meanings                                                                                                                                                                                                                                                                                                                                                                                                               | docs        | Decision flowchart / naming review                                                                                                               |
| 6   | No reserved keywords ⇒ soft-reserved statement-initial words                                                                                                                                                                                                                                                                                                                                                                                                        | docs        | ✅ Resolved: soft-reserved statement-initial-word contract documented in `doc/lale.md`                                                           |
| 7   | `invert` vs `bitwise and`/`or`/`xor`                                                                                                                                                                                                                                                                                                                                                                                                                                | naming      | Rename to `bitwise not` or document the asymmetry                                                                                                |
| 8   | `pointer` type vs `pointer to` operator                                                                                                                                                                                                                                                                                                                                                                                                                             | syntax      | Review the negative-lookahead disambiguation                                                                                                     |
| 9   | `return x` and `read x` must be single-line                                                                                                                                                                                                                                                                                                                                                                                                                         | syntax      | Decide whether multi-line is allowed                                                                                                             |
| 10  | `use` import lists lack a trailing comma                                                                                                                                                                                                                                                                                                                                                                                                                            | syntax      | ✅ Resolved: `use_import_list` accepts a trailing comma (matches arrays/args/params)                                                             |
| 11  | `rewind` name is opaque                                                                                                                                                                                                                                                                                                                                                                                                                                             | docs        | ✅ Resolved: documented as "continue to the next iteration" in `doc/lale.md`                                                                     |
| 12  | `#` is overloaded (compile-time vs introspection vs constants); constant naming mixed (`#main` vs `#source_file`)                                                                                                                                                                                                                                                                                                                                                   | naming/docs | Document; pick one constant convention                                                                                                           |
| 13  | Comment-attachment rules (blank line detaches, indentation tolerated) are invisible                                                                                                                                                                                                                                                                                                                                                                                 | docs        | ✅ Resolved: promoted to a documented section in `doc/lale.md` (blank-line detachment, indentation tolerance, new-line-after is standalone)      |
| 14  | Cosmetic: `kw_bitcast` alignment, keyword-as-literal vs `kw_*`, `to` vs `from`/`over`/`step`, `\u+XXXXXX` escapes, signed `exit program` code, `ms` vs `ms_ln`                                                                                                                                                                                                                                                                                                      | cleanup     | Batch cleanup                                                                                                                                    |
| 15  | Alphabetic infix operators (`or`, `and`, `xor`, `dot`, `cross`) match without a word boundary and sit between optional spaces, so an identifier beginning with one is split — `a oranges` parses as `a or anges`                                                                                                                                                                                                                                                    | syntax      | ✅ Resolved: word-boundary `!identifier_continue` lookahead added after every alphabetic infix operator (and compound-shift/or/xor word)         |
| 16  | ~~Array element types are a flat list (primitives + `pointer` + `single_identifier`) and `type_name` does not recurse, so `[vec3 of f32]` and `[[i32]]` are rejected~~                                                                                                                                                                                                                                                                                              | syntax      | ✅ Resolved: the array element type is a full `type_name`, so `array of array of f32` (jagged) and `2D array of f32` (rectangular) parse         |
| 17  | `a.b.c()` parses as one `fn_call`; `a[0].b()` / `get_a().b()` parse as `member_access` wrapping a `fn_call`, and the `member_access` builder keeps only the member name and drops call arguments                                                                                                                                                                                                                                                                    | AST/syntax  | Unify qualified-call and postfix member-call into one AST shape that preserves arguments                                                         |
| 18  | Runtime `when` parses a mock `else` for a clear error; `#when` (`ct_when`) has no mock `#else`, so a mistaken `#else` yields a cryptic parse error                                                                                                                                                                                                                                                                                                                  | syntax/UX   | ✅ Resolved: `ct_when` accepts a mock `#else` and the analyzer reports a clear error (`#when` does not support an `#else` branch)                |
| 19  | Grammar splits integer literals into `int` (`sign?`) and `u_int` (`"+"?`), but `build_number_literal` ignores which rule matched and re-derives `IntLiteral` vs `UintLiteral` from value and magnitude — grammar and builder disagree on what makes a literal signed vs unsigned                                                                                                                                                                                    | semantic    | Decide grammar-driven vs value-driven literal signedness, then align the grammar and builder                                                     |
| 20  | Loop-header variables cannot carry a unit — the `range` rule (`loop var i as i32 …`) omits the `in <unit>` clause that `var` supports, so `loop var i as i32 in <s> from 1 to 40` is a parse error                                                                                                                                                                                                                                                                  | syntax/docs | Add `(kw_in ~ unit)?` to the `range` rule and thread the unit through the loop variable, or document that loop counters are always dimensionless |
| 21  | `read <target> as text` auto-defines its target without `var`; the target is now a single `single_identifier`, but the implicit definition (vs `loop var`) is still open                                                                                                                                                                                                                                                                                            | syntax/docs | Keep the implicit definition, or require an explicit declaration (`read var x as text` / `var x as text = read line`)                            |
| 22  | `import`/`export`/`use` module boundary and name mangling diverge from the documented design (mangled Lale↔Lale, plain-C FFI). `export C fn` now selects the pure-C name space (LDP-0003 `export C fn`), and LDP-0003 §3.3 settles the import side: `import fn signature` is already the C→Lale form, so it deliberately carries no `C` marker. What remains is aligning `import`/`export` (linker) with `use` (source) and completing the internal mangling scheme | syntax/docs | Align `import`/`export` (linker) with `use` (source); complete the mangling scheme (no `import C` marker: decided against in LDP-0003 §3.3)      |

**Open point 19 — numeric-literal signedness, in detail.** The grammar expresses a
two-way split: `int = @{ sign? ~ digit+ ~ !"." }` and `u_int = @{ "+"? ~ digit+ ~ !"." }`,
with `n_literal = { (float | u_int | int) … }`. Because `u_int` is tried first, it
captures every non-negative integer (including an explicit `+`), leaving `int` to fire
only for a leading `-`. At the grammar level the implied contract is "`u_int` ⇒ unsigned
literal, `int` ⇒ signed literal."

The builder does not honour that contract. `build_number_literal`
(`src/ast/expr_parser.rs`) walks the inner pairs, reads the matched value string, and
re-decides by content: a `.`/`e`/`E` makes it a `FloatLiteral`; a leading `-` makes it an
`IntLiteral`; otherwise it tries `parse::<i64>()` → `IntLiteral`, falling back to
`UintLiteral` only when the value does not fit in `i64`. Consequently a `u_int` match
like `5` becomes an `IntLiteral`, while `9223372036854775808` becomes a `UintLiteral`
only because it overflows `i64` — the grammar's `int` vs `u_int` distinction has no
effect on the emitted AST node.

**Question to resolve:** should a literal's signedness be determined by the grammar rule
that matched (`u_int` ⇒ unsigned, `int` ⇒ signed), or by the value and its magnitude
(the builder's current behavior)? This matters for the "no implicit default type —
literals infer from context" rule. If value-driven is correct, the `int`/`u_int` split is
dead weight and should collapse into a single rule, with the builder remaining the sole
authority on `IntLiteral` vs `UintLiteral`.

**Open point 20 — loop-variable units, in detail.** `var` accepts an optional
`in <unit>` clause (`var_symbol` in `src/grammar/lale.pest`), but the loop
header's `range` rule omits it. The `loop over` → `loop var` rename made the
gap visible: `loop var i as i32` now reads like a `var` declaration, yet
`loop var i as i32 in <s> from 1 to 40` is a parse error. For a dimensionless
counter the restriction is fine, but a floating-point loop over a dimensional
range (`loop var t as f64 in <s> from 0.0 to 2.0 step 0.05`) is a legitimate
pattern. Resolve by adding `(kw_in ~ unit)?` to `range` (and threading the unit
through the loop variable) or by documenting that loop counters are always
dimensionless.

**Open point 21 — `read` target definition, in detail.** The `stdin` rule
(`read <target> as text` in `src/grammar/lale.pest`) accepts a single
`single_identifier` and the AST builder synthesizes an implicit
`var <target> as text` definition (`build_statement` in `src/ast/builder.rs`).
This is the only place in the language where a variable is created without the
`var` keyword: `loop var i as i32` and every ordinary declaration introduce
their variables explicitly. The member-access cleanup (rejecting dotted targets
such as `read obj.field as text`) is done, but the implicit-definition question
is still open — should `read` keep auto-defining its target, or should the
variable be declared explicitly like everywhere else?

Three options:

1. **Keep the implicit definition** — minimal change; `read userInput as text`
   stays valid, but the `var`-less introduction remains an inconsistency.
2. **`read var userInput as text`** — most symmetric with `loop var`, but reads
   awkwardly ("read [a] var [named] …") and stacks `var` on top of an
   already-explicit `as text`.
3. **`var userInput as text = read line`** — makes `read` an expression and
   reuses the normal `var x as T = expr` shape. The most consistent with the
   rest of Lale, but a larger change spanning grammar → AST → semantic → IR →
   interpreter.

**Open point 22 — module boundary and name mangling, in detail.** The three
ways to cross a module boundary are documented one way and implemented another.
`doc/ARCHITECTURE.md` §4.6 describes two mechanisms — `use … from …` loads
symbols from a Lale module's source (symbols must be `export`ed), while
`import fn signature …` declares an external symbol for the linker — and two
name spaces: internal Lale→Lale calls mangle (`name + "_" + types`, C++-style,
overloadable), while `import fn` FFI uses the plain C symbol name. So the
documented design is: `use` = source-level import; `import`/`export` =
linker-level matching; internal Lale functions mangle like C++, while pure C
functions keep their plain name.

The implementation only partly matches:

1. `use … from …` **matches** the docs: it reads the source, checks `export`,
   and rejects circular `use`.
2. `import fn signature …` only **partly** matches. `src/ir_gen.rs`
   `generate_fn_call_expr` has a hard-coded exception: a function is treated
   as plain-C **unless** its name starts with `__lale_`. So "pure C" is
   defined by a name prefix, not by a language construct; `__lale_malloc`
   mangles to `__lale_malloc_u64`, which is what makes it collide with the
   `allocate` keyword's extern hook of the same name.
3. The mangling is `simple_name + "_" + param_types.join("_")` in
   `src/semantic_analysis/sqlite_symbol_management.rs` `define_function` —
   no return type, no unit, no module qualification, matching the doc's own
   "incomplete" caveat.
4. `import fn signature` registers the symbol but emits no body (`FnSignature`
   is skipped in `src/ir_gen.rs` `try_generate_stmt`), so a Lale `export fn`
   and an `import fn signature` that share a mangled name coexist as two IR
   entries rather than one declaration plus one definition.

Proposed design (for sign-off, not implemented):

- `import`/`export` = linker matching, with **Lale** symbols mangled
  (C++-style) so a signature mismatch is a loud link error.
- `use … from …` = source-level import (unchanged).
- A new `C` marker on `import`/`export` selects the pure-C, unmangled name
  space, replacing the `__lale_` prefix convention:

  ```lale
  import C malloc(size as u64) returns pointer
  export C my_callback(x as i32) returns i32
  ```

Completing the mangling scheme (module qualification + full type encoding +
units) is the "Function overloading" work above ([T-007]).

Items already resolved during the review (documented, not open): numeric-literal
form (`.5`/`1.` rejected — write `0.5`/`1.0.0`; see ARCHITECTURE §5.27) and the
subscript-identifier distinction (`x₂` vs `x2` are different names; see `lale.md`
"Subscript Digits").

---

### [T-033] Derived SI units — full aliasing table

Two decisions, both fixed:

1. **Semantic aliasing — YES, scale-1 SI derived units only.** Teach the unit normalizer a
   curated table of named SI derived units and expand each to its base-unit decomposition, so
   the analyzer treats `J`, `kg⋅m²/s²`, and `N⋅m` as the same quantity. This is a pure
   name→base-vector lookup; the `NormalizedUnit` representation (`BTreeMap<String, Rational>`)
   does not change.
2. **Display shortening — NO.** Keep the canonical base-unit output (`kg⋅m²/s²`), which is
   deterministic, unambiguous, and lossless. Do not auto-rewrite a unit into a shorter name.

The scale-1 aliasing table:

| Name             | Expands to       |
| ---------------- | ---------------- |
| `N` (newton)     | `kg⋅m⋅s⁻²`       |
| `J` (joule)      | `kg⋅m²⋅s⁻²`      |
| `W` (watt)       | `kg⋅m²⋅s⁻³`      |
| `Pa` (pascal)    | `kg⋅m⁻¹⋅s⁻²`     |
| `Hz` (hertz)     | `s⁻¹`            |
| `V` (volt)       | `kg⋅m²⋅s⁻³⋅A⁻¹`  |
| `Ω` (ohm)        | `kg⋅m²⋅s⁻³⋅A⁻²`  |
| `C` (coulomb)    | `A⋅s`            |
| `F` (farad)      | `kg⁻¹⋅m⁻²⋅s⁴⋅A²` |
| `S` (siemens)    | `kg⁻¹⋅m⁻²⋅s³⋅A²` |
| `Wb` (weber)     | `kg⋅m²⋅s⁻²⋅A⁻¹`  |
| `T` (tesla)      | `kg⋅s⁻²⋅A⁻¹`     |
| `H` (henry)      | `kg⋅m²⋅s⁻²⋅A⁻²`  |
| `lm` (lumen)     | `cd`             |
| `lx` (lux)       | `cd⋅m⁻²`         |
| `Bq` (becquerel) | `s⁻¹`            |
| `Gy` (gray)      | `m²⋅s⁻²`         |
| `Sv` (sievert)   | `m²⋅s⁻²`         |
| `kat` (katal)    | `mol⋅s⁻¹`        |
| `sr` (steradian) | `rad²`           |

Angle is a **distinct dimension**, not unitless. `rad` is kept as an opaque base-like angle
unit (an 8th base dimension beyond the seven SI base units) and is deliberately **not**
aliased to `1`. `sr` is the scale-1 square of that dimension (`sr ≡ rad²`); the implementation must not special-case `sr` as dimensionless, as some mathematical treatments do. This preserves
strict correctness: an angle can no longer be silently mixed with a plain number (`sin(5)` is
rejected; `sin(5 <rad>)` is required).

Combinations like `N⋅m`, `W⋅s`, `V⋅A`, and `J/m³` need **no** table entry — they normalize
automatically once their constituent named units are recognized (`N⋅m` → `kg⋅m²⋅s⁻²` ≡ `J`).

**Explicitly excluded** (require a magnitude/offset-aware model — post 1.0.0): `L`, `Å`, `eV`,
`bar`, `atm`, `cal`, `min`, `hr`, `°C`, `°F`, `deg`, `grad`, `arcmin`, `arcsec`, … — these
have non-1 scale factors or offsets. The current `NormalizedUnit` is dimension-only
(exponents), so equating them with base units would be silently wrong (e.g. `L` ≠ `m³`; it is
`10⁻³·m³`). The angle units `deg`, `grad`, `arcmin`, `arcsec` share the `rad` dimension but at
a scale factor (e.g. `deg` = π/180 · `rad`), so they too are deferred.

**Why no auto-shortening** — a dimension can have several valid names with different physical
meaning, so auto-picking "the shortest" would silently rewrite intent:

| Dimension    | Could display as | But they mean different things                                        |
| ------------ | ---------------- | --------------------------------------------------------------------- |
| `s⁻¹`        | `Hz`             | frequency — but also `Bq` (radioactivity), `rad/s` (angular velocity) |
| `kg⋅m²⋅s⁻²`  | `J`              | energy — but also `N⋅m` (torque), `W⋅s`                               |
| `kg⋅m⁻¹⋅s⁻²` | `Pa`             | pressure — but also `N/m²`, `J/m³`                                    |

See also [T-008] for the tracked work item.

---

### [T-034] Specification-stability audit

Executed as a table of every implemented behavior, asking whether it is specified and
tested well enough to freeze for 1.0.0:

| Existing behavior   | Implemented | Specified | Tested | Freeze for 1.0.0? |
| ------------------- | ----------- | --------- | ------ | ----------------- |
| integer overflow    | ✓           | ?         | ?      | ?                 |
| float behavior      | ✓           | ?         | ?      | ?                 |
| units               | ✓           | ?         | ?      | ?                 |
| pointer arithmetic  | ✓           | ?         | ?      | ?                 |
| `unsafe`            | ✓           | ?         | ?      | ?                 |
| `ref`               | ✓           | ?         | ?      | ?                 |
| strings             | ✓           | ?         | ?      | ?                 |
| enums               | ✓           | ?         | ?      | ?                 |
| structs             | ✓           | ?         | ?      | ?                 |
| evaluation order    | ✓           | ?         | ?      | ?                 |
| module resolution   | ✓           | ?         | ?      | ?                 |
| overload resolution | incomplete  | —         | —      | blocker           |

Any row that is not both specified and tested is a named 1.0.0 blocker.

---

### [T-035] Systems-foundation (2.0.0) detail

Detailed notes on selected 2.0.0 deliverables (`roadmap.md` §3.3).

**Fixed-address MMIO (item 5).** Accessing a hardware register needs only a
fixed address plus volatile semantics — the latter already provided by import/export
(ARCHITECTURE §5.4). Layout control (item 6) is a _separate_ dependency, needed only to map
a whole C `struct` (e.g. a `GPIO` register block) onto a region, not to access a single
register.

**Debugging support (item 7).** A runtime error already prints a Lale-level call
stack (thread-local `CALL_STACK` in `src/interpreter.rs`). The remaining work is source-level:
breakpoints, single-stepping, and watch expressions, consistent between interpreter and AOT.

**Read-only reference (item 8).** Lale has a declared read-only capability
(`readonly ref of T`), but its by-value default leaves a gap for optimization:
a `ref of T` parameter is treated as writable even when the function never
writes through it. Rather than a `const ref` keyword (rejected — Lale infers
constness from SSA), a read-only reference would be **compiler-inferred**: a
`ref of T` parameter that is never written (directly or through a field/element)
is treated as read-only, for optimization and possibly a lint. Open questions:
detection (given nested writes and aliasing), enforcement (reject writes vs. only use the
fact), and surfacing (how the inferred property is shown, and how it composes with `copy`
and the declared `readonly ref of T`).

**Package hub (item 9).** The `hub` origin and the `version` clause land in
2.0.0, not 1.0.0: 1.0.0 ships `std` and `local` only, both versionless and file-based (a dotted
path maps to a file relative to the importing source; bare directories are illegal). The
`lale-hub` crate is already scaffolded as a placeholder. Open questions for 2.0.0:
package-name scope (multi-segment names), the package entry-file convention, transitive
version conflict resolution, and re-export semantics. See `doc/ARCHITECTURE.md` §4.6.

---

### [T-037] Complex numbers (`c16`/`c32`/`c64`) — design and implementation

Full design record for the 2.0.0 complex-number feature. Overview and version placement in
`roadmap.md` §1 and §3.3; the ABI layout is reserved in 1.0.0 (`roadmap.md` §3.2).

#### Grammar and literals

Every token sequence a complex literal can produce (`4i`, `3+4i`, `3e-5+1.4i`, `-4i`) is
currently a parse error, so recognizing them later is an additive change that cannot alter
the meaning of any existing program. `i` stays a plain identifier: it marks the imaginary
component only inside a complex literal, never a bare identifier.

- Types `c16`, `c32`, `c64` mirror `f16`/`f32`/`f64` with **component-width** semantics:
  `cN` is two `fN` components, `2N` bits total.
- `4i` is a valid standalone **imaginary literal** (real part `0`); `3+4i` (also `3 + 4i`,
  `3-4i`, `3e-5+1.4i`) is a **single complex literal** — one AST node, not a `+`/`-`
  expression — that allows optional spaces around the sign.
- A physical unit on a complex value applies to the whole number.

The `i` is a **tight suffix** — the number and `i` form one atomic token, so `4i` is a
literal but `4 i` is not (this is what keeps `i` usable as an ordinary identifier
elsewhere). The complex literal is a **single construct** — one AST node, not a `+`/`-`
expression — that allows optional spaces around its sign, so `3+4i` and `3 + 4i` are the
same literal. It is tried before the bare number in `n_literal`, and it is distinguished
from a `+`/`-` expression by the trailing `i` on the second operand: `3 + 4` and `a + b`
are arithmetic, while `3 + 4i` is a literal.

```text
imaginary_literal = @{ (float | u_int | int) ~ "i" }          // atomic: "4i", never "4 i"
complex_literal   = { (float | u_int | int) ~ os ~ sign ~ os ~ (float | u_int | int) ~ "i" }
// both are alternatives of n_literal, tried before the bare-number alternative
```

This keeps type inference trivial — the literal is one node whose component width is
assigned from context — and avoids making whitespace significant. Lale otherwise treats
spacing as meaningful only for the unary minus (`-5` is a negative literal, `- 5` is
negation), so the whitespace-sensitive single token would be the murkier route; allowing
optional spaces around the sign is the cleaner one.

#### Embedding and extraction (literal-only widening)

A real value is widened to complex (`r as c64`, real part `r`, imaginary part `0`) only by
an explicit cast — the same rule Lale already applies to integer widening (`i32 → i64`),
because `f64 → c64` doubles the footprint (8 → 16 bytes). A complex value is never narrowed
to real implicitly; extracting the real or imaginary component is always explicit. Literals
are unaffected: a complex literal is one value whose component width is assigned by context,
so `3 + 4i` under a `c64` context is typed directly as `c64` with no conversion, while a bare
`3 + 4i` with no type guidance is an error. (Julia embeds a real variable into a complex one
via implicit promotion; Lale
deliberately does not, for systems-language explicitness.)

#### Extraction operators

Five operators read a complex value's parts, using Lale's existing `… of` form (`value of`,
`#unit of`). Each real-valued result has the component width `fN` that matches the operand's
`cN`:

- `real of z` — the real component, carrying `z`'s unit.
- `imaginary of z` — the imaginary **coefficient** (a real `fN`, not `4i`), carrying `z`'s
  unit.
- `length of z` — the modulus (the distance from the origin, `√(re² + im²)`), a real `fN`
  carrying `z`'s unit.
- `angle of z` — the phase angle, a real `fN in <rad>`. This is the one result that does
  **not** inherit `z`'s unit: it is an angle, not a length.
- `conjugate of z` — the complex conjugate (the mirror image across the real axis), same type
  and unit as `z`.

`real of z` and `imaginary of z` are **assignable**: they name a place in memory that can sit
on the left of `=` — an _lvalue_, like `samples[i]` or `value at p`. `real of z = 5 <m>`
rewrites only the real component. The operand must itself be an lvalue, so
`real of (a + b) = 5` is an error (`a + b` is a computed _value_ — an _rvalue_ — not a place
to write into). `length of`, `angle of`, and `conjugate of` are read-only rvalues:
`length of z = 5` is an error.

This is the first assignable `of`-operator. Every existing `of`-operator (`value of`,
`#type of`, `#unit of`, `size of`) is a read-only query, and the existing
assignable operators (`value at`, the array index `samples[i]`) use `at` or brackets. The
`of` spelling therefore does not by itself promise read-only; `real of` and `imaginary of`
are the deliberate exceptions because they name a mutable component.

`length of` is the one extraction operator that also applies to a rank-1 array. For a
rank-1 array it is the straight-line distance from the origin to the point (the Euclidean
norm), `√(x² + y² + z²)`, the same meaning it has for a complex number. It returns the
element width (`length of (array of f64)` → `f64`) and carries the element unit, and it
composes with the dot product: `length of v = √(v ⋅ v)`. The operand must be a rank-1 array
of floating-point elements or a complex number; an integer element type is rejected until it
is converted.
Applying `length of` to an array of rank 2 or higher is a semantic error whose message
states that the operator applies to a rank-1 array (the vector form) and to complex numbers,
and that higher-rank arrays use `.elements` (how many elements) and `size of` (bytes).
`length of` lands at the same milestone as complex types.

#### Construction

Literals cover literal values — `var z as c32 in <m> = 3.23 + 46.789i` works, and the `i`
is a tight suffix (no space), which is what keeps `i` a usable identifier elsewhere. To
combine two _computed_ reals there is a constructor mirroring the array literal
(`[1.0, 2.0, 3.0]`): `c64(re, im)` builds a complex from two real components of the same width
and unit, yielding `cN in <unit>`. This is distinct from the cast `re as c64`, which widens
a single real to a complex with a zero imaginary part.

#### ABI layout (reserved in 1.0.0)

The 1.0.0 ABI freeze is the single thing that is breaking to change later, so the layout of
`c16`/`c32`/`c64` is specified now (`roadmap.md` §3.2) even though the source-level type
does not yet exist.

#### Square root and domain errors (`sqrt` returns `f64?`)

The real square root returns an optional floating-point value: `sqrt(x) returns f64?`,
yielding `nothing` when `x < 0` and `√x` otherwise. Returning a complex number is rejected
for two reasons — complex types do not exist until 2.0.0, and a result whose type changes
with the sign of the input would be a hidden type change of the kind Lale forbids. Returning
`NaN` is also rejected, because Lale traps on non-finite values. An optional result instead
matches the existing `openFile`/`parse_float` idiom and lets the caller handle a negative
input with `has value` or `has no value`, where the current stdlib `safe_sqrt` would `alert`
and `exit program 1`.

The complex square root is a separate operation that lands with complex numbers:
`sqrt(c64) → c64` returns the principal value and is always defined.

**Open enhancement — compile-time constant detection.** Mirroring the existing constant
overflow/underflow checks, a _constant_ negative argument (`sqrt(-4.0)`) could be a
compile-time error, while a _variable_ argument (`sqrt(x)`) returns `f64?`. This requires
`sqrt` to become constant-foldable and is not a prerequisite for the optional return.

**Related open question — `^`/`pow`.** Fractional powers of a negative base
(`(-1.0) ^ 0.5`) currently trap on `NaN`. Unlike `sqrt`, whose domain is one well-known
case (a negative input), `^` has a domain that depends on both operands, so it is left as a
trap-on-`NaN` operation pending a separate decision.

#### Implementation approach

Complex numbers are represented as a **first-class** type — `IrType::Complex` in the
intermediate representation and `Value::Complex` in the interpreter — rather than desugared
early into a pair of reals. This matches the reserved two-`fN` HFA layout (`roadmap.md`
§3.2) and keeps the assignable projections `real of z = …` and `imaginary of z = …`
straightforward. The transcendental functions they need are added as **externs** (thin
`call_extern` arms plus `add_stdlib_externs` registration), not reimplemented in Lale:
`atan2` is required for `angle of`, while `sqrt` and `hypot` can be derived from the existing
`pow(x, 0.5)` if dedicated externs are not added.

#### Effort estimate

A focused, full-time solo estimate, split by phase:

| #   | Phase                                                                             | Person-days |
| --- | --------------------------------------------------------------------------------- | ----------- |
| 1   | Grammar + tokenizer (imaginary literal, types, operators, constructor)            | 2–3         |
| 2   | AST + type system (`IrType::Complex`, `Value::Complex`)                           | 2–3         |
| 3   | Semantic analysis (literal typing, widening/narrowing, units, lvalue, rejections) | 5–8         |
| 4   | IR generation (arithmetic, extraction, constructor, `length`/`angle`/`conjugate`) | 3–5         |
| 5   | Interpreter (`Value::Complex` arithmetic, transcendentals, extraction/lvalue)     | 3–5         |
| 6   | Externs (`atan2`, `sqrt`, `hypot`) + WASM/demo availability                       | 1–2         |
| 7   | Tests (grammar, semantic, IR, interpreter)                                        | 5–8         |
| 8   | Docs (`lale.md`, `ARCHITECTURE.md`, `ABI_SPECIFICATION.md`)                       | 2–3         |
| 9   | `sqrt` optional (stdlib) + vector `length of`                                     | 1–2         |
|     | **Subtotal (interpreter/reference)**                                              | **24–39**   |
| 10  | AOT conformance                                                                   | 4–8         |
|     | **Total (with AOT)**                                                              | **28–47**   |

Central estimate: roughly **30 person-days (≈ 6 weeks)** for the interpreter/reference
implementation and **≈ 36 person-days (≈ 7–9 weeks)** including AOT conformance; part-time
work stretches this proportionally. The two largest risks are literal context-typing
(`3 + 4i` under a `c64` context) and the lvalue analysis for `real of`/`imaginary of`; the
AOT figure depends on the maturity of the still-future 1.0.0 AOT backend.

### [T-038] Dynamic arrays and general references — implementation tracking

This entry tracks the implementation of the approved dynamic-array design. The design
record is `doc/proposals/LDP-0003-dynamic-arrays-and-views.md`; its §7 is the
acceptance matrix and its §8 records the settled decisions and their rationale. This
entry is the stable pointer into `TODO.md` so the work is visible here.

#### Status

🟢 Implemented: the functional 1.0.0 array design, the 2026-11-27 review
follow-up (direct items and decisions D1–D9), compiler OOM robustness, and the
best-effort §6.1.3 stack lowering are in place. The heap remains the default
representation; the stack lowering is an optimisation only and is never a
semantic promise.

#### Open verification

The cross-backend half of the acceptance matrix is not yet exercised. Its Tier C
rows compare the interpreter against a second backend, so they stay unverified
until the 1.0.0 AOT backend and its interpreter/AOT conformance suite exist
(roadmap §3.2 deliverables 5 and 9; LDP-0003 §7.1 Tier C).
The C-ABI export's **C-side** linkage is likewise structural only — no C caller
exists until the AOT backend can emit the symbol (roadmap §3.2 deliverable 4;
LDP-0003 §3.3).

#### Scope

1.0.0 ships owned dynamic arrays (`array of T`) and general references (`ref of T`
over every value type except another reference or a view; `ref to x`, `readonly`,
`copy of x`, `value at`), with no parameter pass modes (every parameter by value;
`copy` is a definition-site annotation only and callers write `ref to x`), plus
`inline` fields and the FFI ownership modes (`ref`/`copy`/`readonly ref`). Ranged
views (`view of T`, `xs[a to b]`) are deferred to 2.0.0; `may fail` and
reference-liveness (`drop r`) to 1.1. The best-effort §6.1.3 stack lowering is an
optimisation, never a semantic promise (implemented).

#### Progress

- ✅ Grammar and core type: grammar (`array of T`, `ND array of T`, extent clause), AST,
  semantic analysis, descriptor IR type, interpreter memory model.
- ✅ References and resizing: `ref of T` / `ref to x` / `readonly` / `copy of`, the escape
  rule, `inline` fields, `grow` / `shrink`, optional initialisers.
- ✅ General references and no pass modes (LDP-0012, LDP-0013): `ref of T` covers every
  value type except another reference or a view; optional targets; `ref to` literals are
  `readonly`; `value at` / `unsafe value at`; `copy of` for all value types; `ref of lexicon`
  and `readonly ref of lexicon` reference receivers with the operation-scoped origin-slot
  freeze (LDP-0005 rev 38); every parameter is passed by value, `copy` is a definition-site
  annotation only, and callers write `ref to x`.
- ✅ FFI import side: `ref` / `copy` / `readonly ref` parameters and returns,
  two-layer boundary, module globals and arrays across modules.
- ✅ Array operators: element-wise arithmetic, scalar × array, deep equality,
  `dot`, `cross`, matrix × matrix, matrix × vector, `transpose`, `determinant`, `inverse`
  (LDP-0003 §3.7).
- ✅ Specialised vector types removed (`vec2`/`vec3`/`vec4`, their constructors, IR type,
  and instructions); `examples/complex.lale` and the test suite use arrays. ABI 3.0,
  IR format 2.0.
- ✅ `export C fn`: the contextual `C` modifier, the C-ABI type rules (C-compatible
  scalars, `pointer`, and structs of those, `inline` arrays included), the plain C
  symbol name, and the C/Lale export split (`use` does not import a C export).
- ✅ Fill clause: `of N elements filled with v` replaces the bracketed fill value, the
  explicit-count growth form is removed, and a statically zero fill is rejected (a
  runtime zero is a no-op that does not evaluate the value).
- ✅ Best-effort “count never changes” stack lowering (§6.1.3) —
  a function-local array with a provably constant count and a non-escaping
  payload uses an `alloca [N x T]` frame slot instead of a heap payload. The
  analyzer records `variables.stack_lowerable` and clears it on every escape,
  resize, or whole-variable write; element writes to the lowered array itself
  keep the slot (the count is unchanged). IR generation re-checks eligibility
  and keeps the heap on any doubt. The interpreter skips `Storage::Stack` in
  `release_buffer` while still destroying owning elements. Tests:
  `tests/runtime/stack_lowering_tests.rs`; contract: `ARCHITECTURE.md §4.12`.
  A copy binding and all de-optimisation routes keep the heap.
- ✅ Compiler OOM robustness — `src/compiler_oom.rs` and the
  `lale` global allocator print a fixed out-of-memory message (naming the fold
  phase when applicable) and exit 1; no language size cap. Tests:
  `tests/tooling/compiler_oom_tests.rs`; contract: `ARCHITECTURE.md §4.11`.
- ✅ Review follow-up — all direct items and decisions D1–D9 from the 2026-11-27
  review are implemented (2026-11-27); the settled rules and their rationale are
  recorded in LDP-0003 §8.2. General items [T-045], [T-054], [T-055], [T-056],
  [T-057], and [T-058] are done.
- ⬜ Deferred to 1.1: `may fail` and reference-liveness (`drop r`) — roadmap §3.2.1.
- ⬜ Deferred to 2.0.0: ranged views, `readonly view`, view rendering, the view freeze rule,
  zero-copy + own at the FFI boundary.

#### Open verification findings (2026-11-22)

A check against LDP-0003 itself found four correctness/safety gaps and three
diagnostic/test gaps on 2026-11-22. All seven are fixed:

- ✅ **V-1** byte-size overflow panics (Z4.03) — checked byte products; oversized
  `Layout` aborts cleanly.
- ✅ **V-2** zero-before-product not implemented (Z4.04) — the static fold and the
  emitted IR scan every extent for zero first.
- ✅ **V-3** `unsafe decl` accepts owning element types (D1.02) — rejected with the
  cleanup-free message.
- ✅ **V-4** jagged extent clauses bind to the inner array (D1.03) — a nested array
  type no longer takes an extent clause.
- ✅ **V-5** zero-row rectangular partial-index diagnostic (Z2.04) — reports
  `index=[…], dimensions=[…]`.
- ✅ **V-6** `grow xs by 3` reports an internal IR error — a semantic error names
  the fill form instead.
- ✅ **V-7** `debug` of array literals (Z1.02) — a literal has no element type, so
  `debug` asks for a typed operand and the row uses bound fixtures.

Every acceptance row now has a dedicated test: the Z-group rows in
`tests/runtime/ldp0003_zero_extent_tests.rs` (35 tests), Z1.06 in
`tests/runtime/grow_shrink_tests.rs`, and the M1/P1 rows in
`tests/runtime/array_operator_tests.rs` (Z1.01/05/06/08, Z2.01/02/05/11, M1.07,
M1.13/14, P1.03/04 were the missing ones).

#### Acceptance-row traceability

Every row ID in the proposal's §7 matrix appears in the test that covers it,
usually in the test name and otherwise in its doc comment. `M2.07` is the one
exception: ranged views are 2.0.0, so the row is deferred with `view of T`.

| Test file                                          | Row IDs                                                                                                           |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `tests/runtime/ldp0003_zero_extent_tests.rs`       | D1.02, D1.03, M1.12, Z1.01–Z1.05, Z1.08, Z1.10, Z2.01–Z2.06, Z2.11, Z3.01–Z3.05, Z3.08, Z3.10, Z3.12, Z4.01–Z4.04 |
| `tests/runtime/grow_shrink_tests.rs`               | Z1.06, Z1.07, Z3.06, Z3.07, Z3.09, Z3.11, Z3.13, Z3.14, Z3.16, Z3.18                                              |
| `tests/runtime/dynamic_array_tests.rs`             | D1.01, Z2.09, Z2.10, Z3.17                                                                                        |
| `tests/runtime/array_operator_tests.rs`            | M1.01, M1.02, M1.04–M1.11, M1.13, M1.14, P1.01–P1.15, Z1.09                                                       |
| `tests/runtime/unit_query_tests.rs`                | P1.10                                                                                                             |
| `tests/semantics/semantic_error_coverage_tests.rs` | M1.03, M1.13, M1.14, M2.01–M2.06, Z2.07, Z2.08                                                                    |
| `tests/stdlib_io/ffi_return_contract_tests.rs`     | F1.01–F1.07                                                                                                       |

To verify mechanically, extract every row ID from §7 and grep for it under
`tests/`; every ID resolves except `M2.07`.

The fixes also surfaced and closed two defects while the matrix tests were
written (V-10: growing a zero-extent dimension by a nonzero block; V-11: a
function-local jagged fill destroying a descriptor value). The output statements
(`write`, `warn`, `log`) share `debug`'s array-literal rule, so `write [0]` is a
clear semantic error instead of an internal compiler error.

V-8 is fully fixed, including the two constant array forms (seed copies and
enum-variant arrays), so [T-050] is closed. V-9 and V-12 are fixed, so [T-051]
is closed too. A second pass found and fixed **M-1** (array source properties are
now validated in every member-access position); every L-/D- item from that pass
has also been resolved (rows restated, plan text corrected).

The 2026-11-27 review follow-up (a self-review plus two external reviews) is
complete; all direct items and decisions D1–D9 are implemented, and the settled
rules and their rationale are recorded in LDP-0003 §8.2.

#### Design

Approved; decisions and open points are recorded in
`doc/proposals/LDP-0003-dynamic-arrays-and-views.md` (§8.1), with the rationale
for settled decisions in §8.2.

#### Depends on

Nothing outstanding for the implemented semantics — the 1.0.0 freeze of
dynamic-array semantics sits on the stable semantic foundation that roadmap §3.2
deliverable 1 provides. The cross-backend half activates with roadmap §3.2
deliverable 5 (AOT backend) and deliverable 9 (interpreter/AOT conformance
suite); the C-side linkage half activates with deliverable 4 (C callback ABI
under AOT). Neither is outstanding work for the array implementation.

#### Effort

Implemented; the only remaining work is verification that activates with the AOT
backend (see Open verification above).
