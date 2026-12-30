# LDP-0014 Implementation Plan

**Proposal:** [LDP-0014 — Output Formatting](LDP-0014-output-formatting.md), revision 21
**Status:** Implemented (interpreter backend) — see §5
**Scope:** `as text` conversion, format clause grammar, modifier validation,
numeric/binary/byte formatting, `summary`, composite/enum/optional/lexicon
formatting, debug-only pointer rendering, string brace escapes, docs and tests
**Baseline:** `0.3.1`, IR version 2.0
**Last updated:** 2026-12-30

> **Terminology:** This document follows [Lale Terminology](../terminology.md).
> "Text" is the Lale type; "reference" is a non-owning `ref of T`.

## 1. Architecture Decisions

### 1.1 Reuse `ConversionExpr` instead of a new `Expr` variant

A format clause is lowered into the existing `ConversionExpr` node:

```rust
pub struct ConversionExpr {
  pub operand: Box<Expr>,
  pub target_type: TypeName,
  pub location: SourceLocation,
  /// Format clause attached to this conversion, if any.
  pub format: Option<FormatClause>,
  /// True when the clause introduced the implied `as text` conversion
  /// (`{age format width 6}`), rather than an explicit `as text`.
  pub implicit_text: bool,
}
```

- `age as text format width 6` records `format: Some(..)` on the explicit
  `as text` conversion.
- `age format width 6` in a slot or statement creates an implicit conversion to
  `text` with `format: Some(..)` and `implicit_text: true`.
- `age as i64 format width 6` keeps `target_type = i64` and `format: Some(..)`;
  semantic analysis rejects it.
- A second clause through parentheses wraps the already-formatted conversion in
  a fresh implicit conversion; semantic analysis reports the second clause.

This avoids a new `Expr` variant and keeps `as text` and formatting as one
operation, as required by the LDP ("One operation, not a conversion followed by
modifiers").

### 1.2 Runtime formatting lives in one pure module

Create `src/output_format.rs` containing:

- `FormatOptions` parsed from a packed flags word and the five parameter words
  (width, places, significant, limit, group).
- `FormatKind`, `Alignment`, `Padding`, `SignMode`.
- `format_signed`, `format_unsigned`, `format_float`, `format_bool`,
  `format_char`, `format_byte`, `format_text`, `format_binary`,
  `format_pointer`.
- Exact decimal expansion of a known binary `f64` value using a minimal
  big-integer implementation (base 1e9 limbs), round-half-to-even at the
  required decimal position, carry propagation, and notation selection after
  rounding.
- Locale-independent rendering: `.`, lowercase `e`, uppercase hexadecimal,
  ASCII space grouping.

The interpreter exposes one external hook per value category, matching the
LDP implementation boundary:

| Hook                    | Arguments                                                          |
| ----------------------- | ------------------------------------------------------------------ |
| `__lale_format_i64`     | value, flags, width, places, significant, limit, group             |
| `__lale_format_u64`     | same                                                               |
| `__lale_format_f64`     | same                                                               |
| `__lale_format_bool`    | same                                                               |
| `__lale_format_char`    | same                                                               |
| `__lale_format_byte`    | same                                                               |
| `__lale_format_pointer` | same                                                               |
| `__lale_format_text`    | ptr, bytes, chars, flags, width, places, significant, limit, group |
| `__lale_format_binary`  | ptr, bytes, flags, width, places, significant, limit, group        |

Each hook allocates a checked owned `text` result and returns a `text` struct.
Floor values return a normal runtime error for computed `group 0` or
`significant 0`, and allocation failure uses the normal error mechanism.

### 1.3 IR generation threads one format specification

Add to `IrGenerator`:

```rust
#[derive(Clone)]
struct FormatSpecIr {
  flags: u32,
  width: Option<ValueId>,
  places: Option<ValueId>,
  significant: Option<ValueId>,
  limit: Option<ValueId>,
  group: Option<ValueId>,
}
```

- `FormatSpecIr::default()` is the unformatted representation.
- Evaluating a clause generates the value first, then evaluates each modifier
  operand once, left to right, into these `ValueId`s. The same `ValueId`s are
  passed to every recursive embedded formatter, implementing O12.
- Recursive helpers (`generate_struct_json`, `format_value_piece`,
  `format_lexicon_value`, array formatters) read the current `FormatSpecIr`.
- Per-enum formatters gain six spec parameters (flags plus five values) and
  forward them to their variant helpers. Calls pass the current spec or
  constants for the default spec.
- Scalar leaf helpers ignore modifiers that do not apply to their type. This
  implements recursive composite applicability without runtime type dispatch.
- Optional absent text formatting masks `limit` unless the payload type accepts
  it (`text` or `binary`), so an optional integer in a mixed composite is not
  limited.

### 1.4 Semantic validation context

`SemanticAnalyzer` gains:

- `format_root_allowed: bool`: true only for the root expression of a slot, or
  the value expression of `write`, `write inline`, or `debug`.
- `debug_context: bool`: true while visiting a `debug` operand (including its
  template slots), to allow pointer-bearing values.
- `in_slot: bool`: true while visiting a slot expression, to reject nested
  slots.

`visit_expr` is overridden in the analyzer to consume `format_root_allowed`
once for the current expression, so only the root can carry an implicit
format clause.

A recursive leaf walker over type strings determines modifier applicability:

- references are read through;
- optionals recurse into the payload;
- composites recurse into fields; enums recurse into all variant fields;
- arrays recurse into the element;
- lexicons recurse into the declared value type `T` (statically homogeneous).

A leaf is classified as signed integer, unsigned integer, float, `bool`, `char`,
`byte`, `text`, `binary`, `pointer`, or unsupported. A modifier or format kind
is accepted when at least one leaf accepts it; otherwise it is a compile error.
Pointer-bearing types are rejected outside `debug` with the `debug p` hint.

## 2. Work Items

### 2.1 Grammar and AST

- `src/grammar/lale.pest`
  - Add `\{` and `\}` to `character`; add `{`/`}` handling in `expand_escapes`.
  - Add `format_clause`, `format_modifier`, `format_kind`, and
    `bounded_expression` rules.
  - Append `(os ~ format_clause)?` to each expression operand.
  - Keep `format` and every modifier word contextual with
    `!identifier_continue`.
  - Accept lowercase hex digits in `0x[...]` literals; leave validation to the
    builder.
- `src/ast/definitions.rs`
  - Add `FormatClause`, `FormatModifier`, `FormatModifierKind`, `FormatKind`,
    `AlignmentMode`, `PaddingMode`, `SignMode`.
  - Add `format` and `implicit_text` to `ConversionExpr`.
- `src/ast/expr_parser.rs`
  - Register `Rule::format_clause` as the highest postfix op.
  - Build format clauses in `apply_postfix` and attach them per §1.1.
  - Accept lowercase hex in `build_binary_literal`.
- `src/ast/builder.rs`
  - No change needed for statements: `expression` already carries the clause.
  - Update `build_debug` expression text? Keep existing source text; formatting
    suffix is built from the typed operand after generation.
- `src/ast/visitor.rs`
  - No new expression variant is required; conversion visit covers it.
  - Update exhaustive matches on `ConversionExpr` if fields are destructured.
- `src/ast/token_stream.rs`
  - Contextual modifier words are not reserved keywords; no classification
    change. Verify `format` identifier tokens still classify as identifiers.

### 2.2 Semantic analysis

- `visit_conversion`:
  - Handle `target_type == "text"` before `TypeValidator` numeric rules.
  - Reject raw pointers and pointer-bearing values outside `debug`.
  - Validate the format clause source type, position, modifiers, operands,
    units, duplicates, conflicts, constant domains, and constant `group 0` /
    `significant 0`.
  - Enforce modifier operands are unitless `u32`; acknowledge `n_literal`
    negative constants and reject them.
  - Reject a second clause on the same operand.
  - Accept optional `limit` only when payload accepts `limit`; absent binary is
    limited as text by IR semantics.
- `visit_string_literal`:
  - Mark each embedded expression as a slot root; reject nested slots; reject
    pointer-bearing slot values outside `debug`.
- `visit_stdout` / `visit_debug` / `visit_stderr` / `visit_log` /
  `visit_alert_stmt`:
  - Mark root positions per §1.4.
  - `write`/`write inline`/`warn`/`alert`/`log` reject pointer-bearing values;
    `debug` allows them.
- `visit_expr` override for root-flag consumption and `Grouped` propagation.
- Type inference: `ConversionExpr` already returns its target type (`text` for
  format clauses).
- Unit computation: `ConversionExpr` remains the operand's unit; formatting
  produces unitless text. Accept unit-bearing numeric values and omit units.
- Const folding: `ConversionExpr` to `text` is not a compile-time constant;
  keep existing constant rules (return `Unknown`) for formatting.

### 2.3 Runtime formatting

- Create `src/output_format.rs` with pure testable functions.
- Implement exact binary-to-decimal expansion:
  - `f64` decomposed to `m × 2^e`.
  - `e >= 0`: integer via big integer shift.
  - `e < 0`: `m × 5^(-e)` big integer, decimal point `-e` digits from the right.
  - Exact decimal exponent from the exact digits; power-of-ten boundary belongs
    to the higher exponent.
  - Round-half-to-even with exact tie and remainder detection; carry
    propagation updates digits and exponent.
  - Subnormals use the same path (no flush to zero).
- Implement default shortest rendering from the existing Ryu output, parsed into
  exact shortest digits and decimal exponent, then rendered in the requested
  fixed/scientific notation; default float threshold `1e-4` inclusive to `1e16`
  exclusive.
- Zero and special-value rules per the LDP, including negative zero and
  explicit `scientific` mantissa digits.
- Sign-magnitude integer bases with safe minimum signed magnitude.
- Binary grouping/limit/width, byte two-digit uppercase hex, pointer `0x` +
  uppercase hex (`0x0` for null), text limit in code points, width/alignment in
  code points, padding ordering.
- Column/sign zero padding outside grouping; `center` remainder on the left.
- Resource guard: cap generated digit/width expansion at a high sane limit
  (e.g. 16 MiB) and return a runtime error instead of OOM/clamping.
- Unit tests inside `src/output_format.rs` for exact rounding, carries,
  thresholds, zero, subnormals, signs, grouping, and padding.

### 2.4 Interpreter hooks

- Add handlers in `call_extern` for the nine hooks in §1.2.
- Return text structs with byte and character counts.
- Computed `group 0` / `significant 0` return an error.
- Use checked text allocation so `--alloc-fail-at` can exercise failures.
- Keep handler logic thin: argument extraction, calls into `output_format`,
  return value construction.

### 2.5 IR generation

- Add `FormatSpecIr` to `IrGenerator` and default initialization.
- `Expr::Conversion` to `text`:
  - Generate operand value, then evaluate modifier operands (if any), then
    format with the resulting spec.
  - Route all source categories (scalars, text, binary, byte, optional,
    reference, composite, enum, arrays, lexicon).
- Default rendering paths use `FormatSpecIr::default()`:
  - scalar `value_to_text_ptr` arms call the new hooks;
  - `format_value_piece` applies layout/limit to embedded content before
    quoting/wrapping;
  - text fields in composites escape quotes, backslashes, and control
    characters (new internal helper or interpreter hook);
  - binary default becomes uppercase hex (quoted in composites, unquoted at top
    level); `summary` uses the existing T-059 placeholder, unquoted;
  - byte default becomes two uppercase hex digits, quoted in composites;
  - pointer rendering is added only to `debug` paths (`0x` + uppercase hex;
    composite debug field shape `{"value": "0x...", "type": "pointer"}`).
- Composite/enum/optional/lexicon/array recursion threads current spec.
  - Enum helper signatures gain six spec parameters.
  - Metadata formatting (array dimensions, keys) uses the default spec.
  - Optional absent uses text layout; `limit` masked unless payload accepts it.
  - Mixed alignment jitter follows from leaf defaults.
- `summary`:
  - `FormatSpecIr` carries a summary flag; binary leaves format with the
    placeholder and apply text layout to it.
  - Wrap formatting generation with `begin_binary_format`/`end_binary_format`
    when summary is used, preserving shared counters inside a print statement
    and independent counters for standalone conversions.
- Debug:
  - `debug` root accepts pointer-bearing operands with default or explicit
    spec.
  - `debug` composite/optional/reference pointer fields render via pointer
    helper.
- Atomicity:
  - Keep all formatting before `generate_output_text`; errors abort before the
    write call, so no partial statement output is emitted.

### 2.6 Documentation and tooling

- Update `doc/lale.md`: `as text`, format clause, modifiers, numeric and
  binary/byte representation, composites/enums/optionals/references/pointers,
  escapes, `summary`, migration notes.
- Update `doc/terminology.md` only if a new term is introduced (none expected;
  confirm "text"/"reference" usage).
- Update `doc/TODO.md` for the removal of the "no number formatting" limitation
  and the `as text` conversion.
- Update VS Code syntax highlighting for `format` modifier words if a grammar
  file exists.
- Update existing tests whose expected output changed:
  `tests/stdlib_io/byte_and_binary_tests.rs`,
  `tests/stdlib_io/binary_literal_tests.rs`,
  `tests/stdlib_io/lexicon_output_tests.rs`, and IR-shape assertions in
  `tests/stdlib_io/integration_write_test.rs`.

### 2.7 Tests

Add focused suites grouped by domain:

- Parser tests: format clause allowed forms, contextual modifier words as
  identifiers, empty list, second clause, bounded operands, brace escapes,
  lowercase hex literals.
- Semantic tests: matrix allowed/rejected combinations, duplicate/conflicting
  modifiers, operand type/unit, constant zero/negative, pointer diagnostics,
  optional `limit`, lexicon static applicability, composite no-applicable-modifier
  error, nested slot, statement position rules, clause position rules.
- Runtime formatting tests:
  - numeric exact-rounding cases, carry, threshold, zero, subnormals, special
    values, `places`/`significant`, sign-magnitude hex/octal/binary including
    signed minima, grouping, padding, alignment;
  - text width/limit code points, binary/byte defaults and grouping/limit,
    `summary` counters/dedup/frozen standalone conversion, composite/enum
    rendering and recursion, optional semantics and jitter, combined
    optional/composite `limit`, reference read-through, pointer debug
    representation and release build omission;
  - atomicity test with a failing second slot;
  - computed `group 0` / `significant 0` runtime errors;
  - locale independence under a non-English `LC_ALL` where available.
- Unit tests for `output_format.rs`.

## 3. Implementation Order

1. Plan and self-review (this document).
2. Grammar, AST types, parser attachment, string escapes, binary literal case.
3. `output_format.rs` pure logic and unit tests.
4. Interpreter extern hooks.
5. Semantic validation and tests.
6. IR generation for `as text` and format clauses, scalar defaults.
7. Composite/enum/optional/lexicon/array recursion and `summary`.
8. Debug pointer support and hardening.
9. Docs, existing test migration, full validation.

## 4. Self-Review of the Plan

Checked against LDP-0014 rev 21:

- **No new `Expr` variant**: `ConversionExpr` carries the clause. Verified that
  `as text` remains one formatting operation and that explicit `as text` is
  distinguishable from the implied conversion at statement/slot position.
- **Pointer policy**: raw pointers, optional pointers, references to pointers,
  and pointer-bearing composites are rejected outside `debug`; only `debug`
  renders `0x` uppercase hex (`0x0` for null). The diagnostic hint is present.
- **Optional rules**: applicability is static from payload; `limit` is rejected
  on `optional i32`; absent `nothing` uses text layout and code-point limit;
  present binary limits bytes; absent integer does not inherit a composite
  `limit`.
- **Lexicon homogeneity**: applicability checks only the declared value type
  `T`; no runtime type dispatch.
- **Modifier operands**: bounded expressions, `u32` and unitless, bare literal
  infers `u32`, constant negative rejected, member/index requires parentheses,
  direct calls are `primary`.
- **Exact rounding**: algorithm rounds the exact binary value, detects ties
  exactly, propagates carries, selects notation after rounding, and handles
  zero/subnormals/special values.
- **Atomicity**: all values format to owned text before output emission;
  errors abort before the write path.
- **Summary scope**: shared counter inside one print statement through existing
  depth-guarded state; standalone conversion resets/releases its own counter;
  frozen text never re-enters bookkeeping.
- **Composite layout**: width/limit apply before quotation and wrappers;
  quotation does not count toward field width.
- **String escapes**: `\{` and `\}` added without rejecting unescaped `}`.
- **Backward-compatible defaults**: binary and byte default changes are
  documented as observable migration and existing tests are migrated.
- **Constraints**: no new `.unwrap()`/`.expect()` in non-test code; clippy
  clean; markdownlint/prettier applied to modified docs.

One implementation note from the review: `bounded_expression` is permissive
because `primary` also matches `nothing`, lexicon literals, and `allocate`; the
semantic operand type/unit check is the gate that rejects them, as the LDP
requires.

## 5. Implementation Status

Completed:

- Grammar, AST, parser attachment, `\{`/`\}` escapes, case-insensitive binary
  literal input, and the format-clause precedence chain.
- `src/output_format.rs` with exact-binary rounding, locale-independent
  rendering, numeric/text/binary/byte/pointer formatters, resource limits, and
  unit tests.
- Interpreter formatting hooks and checked result allocation; failed formatting
  produces no partial output and reports through the normal error stack.
- Semantic validation for clause positions, the modifier matrix, bounded `u32`
  operands, constant versus computed zero/negative operands, optional static
  applicability, composite no-applicable-modifier checks, lexicon declared-type
  applicability, pointer debug-only diagnostics, and the parenthesisation hint.
- IR generation for `as text`, format clauses, scalar/optional/composite/enum/
  array/lexicon recursion, `summary` counters/dedup, binary/byte quoting, fixed
  and dynamic array element formatting, and ownership release of consumed
  temporaries.
- Acceptance tests in `tests/stdlib_io/output_formatting_tests.rs`, unit tests
  in `src/output_format.rs`, existing test migration, and documentation updates
  in `doc/lale.md` and `doc/TODO.md`.

Remaining/notes:

- The AOT backend and interpreter/AOT parity remain T-002 work; its parity
  criteria must carry the pointer-address exemption (format, not address).
- Formatting result allocations are counted by `--alloc-fail-at` with a distinct
  "allocation failed while formatting a value" message; unrelated allocation
  sweep helpers skip that output-work failure when scanning program copies.
