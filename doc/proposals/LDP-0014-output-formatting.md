---
number: LDP-0014
title: Output Formatting
scope: language
milestone: 1.0.0
status: proposed
revision: 21
author: (maintainer)
created: 2026-12-28
decided:
implemented:
docs-touched: doc/lale.md, doc/terminology.md, doc/TODO.md
---

# LDP-0014: Output Formatting

## Summary

Lale's output formatting is part of the language, not a text value interpreted
at run time. Formatting is a postfix clause introduced by `format`, applied to
a value and producing `text`. It may be used inside a text-literal slot, in
`write`/`debug` statements, and in an expression position after `as text`.
Format kind, modifier set, and value type are checked by the compiler; the
values of computed width, places, significant-digit, limit, and group
parameters are checked at run time. The proposal also defines the default
output of `binary` and `byte` values, the binary-only `summary` placeholder,
and a debug-only rendering for raw `pointer` values.

This proposal also introduces the `as text` conversion. It does not exist in
the current codebase; the type conversion validator rejects numeric-to-text
conversions. Defining that conversion is a prerequisite of this proposal and
is part of its scope. `as text` deliberately rides on this proposal because
formatting is its first and only consumer today; a separate LDP would add
cross-reference overhead without a second consumer yet. The conversion's
responsibilities are those defined elsewhere: ownership and temporary rules
are LDP-0003's, the numeric-to-text type check belongs to the type validator,
and interpreter/AOT parity is T-002's. Lale 1.0.0 has no concurrent-execution
semantics for formatting operations. Each enclosing output operation owns its
`summary` counter; a standalone `as text format summary` conversion owns its
own counter.

## Motivation

Formatted output is a common source of defects in C-family languages because
the format specification and the value travel through separate channels and
are never checked against each other. A mismatch is not a diagnostic but
undefined behaviour.

Lale avoids this class of defects structurally:

- The format specification is syntax and is parsed by the Lale compiler.
- The value's type is known at compile time and is checked against every
  modifier.
- A template is not a value. It cannot come from a variable, a file, or user
  input, so format-string injection cannot arise. External text can still be
  a _value_ in a slot; it can never be the specification.

Rust and Python offer type-aware formatting with `{}` placeholders, but their
format specifications are still text parsed at compile time (Rust) or run
time (Python). C offers neither type checking nor any protection against
externally supplied formats. Lale closes both gaps.

Units are deliberately not handled by formatting. A user who wants a unit in
the output writes `#unit of` explicitly.

## Design

### Forms, one definition

Formatting appears in three forms with identical semantics:

```lale
var foo as text = age as text format padding spaces, width 6
write "Age: {age format padding spaces, width 6}"
write payload format limit 5, group 2
```

An `as text` expression is the general case. A slot in a text literal and a
statement-level clause on `write`/`debug` are not separate formatting
mechanisms; they apply the same operation. The result of
`age as text format ...` is an ordinary `text` value and can be stored,
concatenated, passed to a function, or placed in a lexicon.

No method-style form such as `age.format(...)` is introduced: Lale has no
method-call syntax. (Dot syntax exists for composite fields, `.elements`,
`.bytes`, and module-qualified paths, not for value operations.)

### One operation, not a conversion followed by modifiers

`v as text format ...` is a single operation: formatting. It is type-checked
against the type of `v`, and its result is `text`. There is no intermediate
text value that the modifiers would then operate on. That is why numeric
modifiers are legal here at all: `places`, `sign`, and the format kinds are
checked against the type of `v`, not against a pre-existing text value.

The same operation is used by the statement-level clauses on `write` and
`debug` and by direct formatting inside a slot.

The implicit text conversion applies to a _plain_ slot expression only:

```lale
write "Count: {n + 1}"                  // n + 1 is converted at slot top level
write "Age: {age format width 3}"       // conversion is part of the format clause
```

### The `as text` conversion (new)

`as text` converts a value to `text`. It is defined by this proposal.

- Supported for integer and floating-point types, `text` (no-op), `bool`,
  `char`, `byte`, `binary`, references, and optional values (a present optional
  renders its payload; `nothing` renders as `nothing`; modifiers follow the
  payload type as described in the matrix). A raw `pointer` is not supported by
  `as text`; its address is rendered only by `debug`. Optional modifier applicability
  is determined statically from the payload type: a modifier accepted by the
  payload applies to a present payload and is ignored for an absent value,
  except layout modifiers (`width`, alignment, `padding spaces`), which always
  apply to the absent text `nothing`. `limit` applies to an absent optional as
  text only when `limit` is already statically applicable to the payload type
  (`text` or `binary`); `limit` on an optional integer is a compile error.
- For integers, floats, and `byte` it produces the default representation
  described below (`byte` renders as two uppercase hex digits with no `0x`
  prefix).
- `binary as text` produces the same default representation as `write`/`debug`:
  uppercase hex digits per byte, no prefix, no square brackets, with the same
  `group`, `limit`, and `summary` modifiers. It returns unquoted text; the
  quotes used for binary values inside composites are a composite formatting
  rule, not part of `as text`. `as text` does not add `debug` metadata.
- Units are not emitted; a unit-bearing numeric value converts to its numeric
  part, and `sign` remains available for signed numeric values with units.
- The result is a new `text` value owned by the expression result, following
  the ownership and temporary rules of LDP-0003.
- A reference reads through to its target and uses the target's representation
  and modifiers, matching `write`. A `pointer` is **not** convertible with
  `as text` and has no `write`/slot representation; pointer addresses are
  rendered only by the `debug` statement, as `0x` followed by uppercase
  hexadecimal address digits (null is `0x0`; non-null addresses at natural
  width with no leading zeroes; address width is architecture- and
  runtime-dependent). `pointer` is not a numeric type and has no format kinds,
  so `write p`, `p as text`, and `write p format hexadecimal` are compile
  errors; `debug p` prints the address in a debug build.
- Composite types and enums (and containers) have an `as text` conversion
  that behaves the same way as the `write` statement's default formatting.
  For composite values this is the values-only composite rendering including
  the `{"TypeName": {...}}` wrapper (with text, binary, and byte fields
  quoted); `debug` metadata is not added by `as text`. Format clauses still
  apply to applicable embedded values (see **Composite formatting clauses**).
  Enums follow the T-059 form (variant names are free; these examples follow
  `doc/lale.md`): zero-argument variants render as the bare variant name
  (`red`, `Point`), and variants with payloads as
  `VariantName(fields)` (`Circle(3.14)`); `as text` does not add the enum type
  name. Inside `VariantName(...)`, fields are comma-and-space separated, each
  field rendered by its own type (`text`, `binary`, and `byte` quoted; numbers
  bare; nested composites with their type wrapper), and the parentheses remain
  even for a single field. Zero-argument variants are intentionally bare in
  values-only output; `debug` carries the type. Composite rendering is
  JSON-shaped for its type wrappers and quoted fields, but enum payloads use
  the `VariantName(...)` form and unquoted zero-argument names; the result is
  not guaranteed to be valid JSON and is not a stable serialization or
  round-trip format. `as text` exposes this same representation.

### Format clause

A format clause is `format` followed by one or more comma-separated
modifiers. It is a postfix construct of the expression grammar and may also
follow the value expression of a `write`/`debug` statement.

```lale
write "Hello {name}!"
write "Ratio: {ratio format padding zeros, width 10, places 3}"
write "Hex: {flags format hexadecimal, padding zeros, width 8}"
write "Value: {big format scientific, significant 6}"
write payload format group 2
write payload format limit 5, group 2
debug payload format summary
```

Where the clause is allowed:

- After `as text` in any expression position:
  `age as text format width 6`.
- Directly on the top-level value inside a slot, where it implies `as text`:
  `{age format width 6}` is `{age as text format width 6}`.
- On the top-level value expression of a `write`, `write inline`, or `debug`
  statement: `write payload format group 2`, `debug payload format summary`.
  `debug` accepts the same modifier grammar and type rules as `write`, with an
  additional debug-only exception for pointer-bearing values: raw pointers,
  optionals containing pointers, references to pointers, and composites
  containing pointer fields. Pointer values are rendered using their debug
  address representation; pointer format applicability remains restricted to
  `width`, alignment, and `padding spaces`. It adds its ordinary
  timestamp/type/unit metadata after formatting.
- Nowhere else. The clause is not allowed in a nested subexpression of a slot
  or of a `write`/`debug` value expression unless the operand is explicitly
  converted: `write "x" ~ (age format width 6)` is a compiler error; write
  `write "x" ~ (age as text format width 6)` instead. `age format width 6`
  outside a slot and `age as i64 format width 6` are compiler errors.

The keyword `format` is contextual. It is recognised as a clause only in the
positions above, with an `!identifier_continue` guard, so a variable named
`format` remains usable. It does not collide with `with` in
`loop over lex with key and val` or in array fill (`... filled with expr`),
which keeps its own contextual rules unchanged.

An empty modifier list is a parse error, and an immediate second `format`
clause without parentheses is also a parse error. A second `format` clause on
the same operand reached through parentheses, or a statement-level clause
combined with an expression-level clause, is a compiler error.

### Precedence

The clause is the last postfix step, after `as`. The existing pest grammar has
one flat expression rule; arithmetic precedence and associativity are applied
by the Pratt parser in `src/ast/expr_parser.rs`, not by separate rule levels.
The proposal adds the clause to that postfix chain:

```pest
// Existing postfix rules in src/grammar/lale.pest.
postfix_core = _{
    member_access | arr_index | superscript_power | conversion |
    unsafe_bitcast_wrapper | has_no_value_op | has_value_op | try_propagate_op
}
postfix = _{ postfix_core | exists_op }

// Proposed: the clause follows the complete postfix chain (including `as`).
format_clause = {
    "format" ~ !identifier_continue ~ ms_ln ~
    modifier ~ (os_ln ~ "," ~ os_ln ~ modifier)*
}
expression = {
    os ~ prefix? ~ (key_in_expr | primary) ~
    (os? ~ postfix)* ~ format_clause? ~
    (os ~ infix ~ os ~ prefix? ~ primary ~ (os? ~ postfix)* ~ format_clause?)*
}
```

The pest rule is permissive; the semantic checks above restrict the clause to
the allowed positions. Grammar acceptance is independent of semantic
permission: the grammar recognises the syntactic form of a format clause
wherever the expression rule allows it, while the semantic validator decides
whether the enclosing context permits formatting. A syntactically valid clause
in a forbidden position is a compile-time error, not a parse error.

The existing postfix operations (`x.field`, `xs[i]`, `?`,
`has value`/`has no value`, `unsafe bitcast`, and multiple `as`) bind tighter
than or equal to `as`, and therefore tighter than the format clause. A direct
call is a `primary` operand (`f(x)`), while a dotted call is `member_access`
(`p.m(x)`). The `format` clause applies to the value on its left; the bounded
modifier operand follows the modifier on its right. Thus
`write payload format limit f(x)` uses the call as the bounded operand, and
member access or indexing need parentheses:
`write payload format limit (f(x).y)`.

Because the clause takes bounded operands (below), it does not swallow the
rest of the expression:

```lale
write "{a + b as text format width 6}"      // a + ((b as text) format width 6): error, number + text
write "{(a as text format width 6) ~ b}"   // allowed when b is text
write "{(a + b) as text format width 6}"   // allowed when a and b are numbers
```

Formatting a compound arithmetic expression requires parentheses around it.
Formatting may then be used as an operand of `~` or another operator if the
resulting types match.

### Modifier operands

`width`, `places`, `significant`, `limit`, and `group` take a _bounded_ expression: a
literal, an identifier, a call, or a parenthesised expression. They do not take
a trailing arithmetic expression. `summary` takes no operand.

```lale
var age_text as text = age as text format width w       // allowed
write "Ratio: {ratio format width (w + 2), places p}"   // allowed
write "{age as text format width 6 ~ \"!\"}"            // width 6 applies, then ~ concat
write payload format limit 5, group 2                   // allowed
```

The value expression is evaluated once, before the modifier operands. The
bounded-expression rules apply independently per modifier. After the value,
modifier operands are evaluated left to right through the modifier list, and
side effects inside a modifier expression occur in that order before output is
produced. For a composite, each modifier operand is evaluated **once per
clause**, before formatting, and the resulting value is used for every
applicable embedded value (O12).

Member access and indexing require parentheses to be a bounded operand
(`width (p.x)`). Direct calls are `fn_call` in `primary`, so
`limit next_limit()` is a bounded operand. A typed literal requires
parentheses: `width (5 as u32)` parses, while `width 5 as u32` is a parse error
because `as` is a postfix step; bare literals infer `u32` and need no
conversion. Other forms that `primary` matches, such as `nothing`, lexicon
literals, and `allocate`, are rejected in modifier position by semantic
checks.

The operand type must be `u32` and must be unitless; all other integer types
(including signed integers, `u8`, `u16`, `u64`, and `byte`) are rejected. A bare
integer literal infers `u32` as both its default and required type, so `width 6`
needs no cast. Because the operand is unsigned, a constant negative literal such
as `width -1` is a compile error and a computed negative value cannot arise.
Negative numeric literals are part of `primary` (through `n_literal`), so
`width -1` parses and reaches the semantic check; unary negation of a variable
is not a `primary`, so `width (-w)` is required.

For the constant checks below, **constant** means a literal or an expression
that Lale's compile-time constant rules fold to a value (see `doc/lale.md`
Global Variable Initializers and constant arithmetic rules); a variable whose
value can change at runtime is not constant. Thus `group 0` and
`group (4 - 4)` are compile errors, while `group (a - a)` with runtime `a` is a
computed zero checked at run time; the same rule applies to `significant`.

Domains: `width 0` (no padding) and `places 0` (no decimal point) are allowed;
`limit 0` is allowed (see **`limit`**); `significant 0` and constant `group 0`
are compile errors; a computed `significant` value of 0 or computed `group`
value of 0 is a run-time error.

- `limit N`: the unit is **bytes** for `binary` and **code points** (the unit of
  `.chars`) for `text`.
- `group N`: the unit is **bytes** for `binary` and **digits** for numeric
  values.

### Modifier list

Modifiers are comma-separated key-value pairs or standalone format kinds, in
any order. Each modifier may occur at most once; additionally, at most one
format kind, at most one alignment, at most one `padding`, at most one `sign`, and
at most one of `places` and `significant` may appear.

| Modifier      | Value               | Meaning                                                                                      |
| ------------- | ------------------- | -------------------------------------------------------------------------------------------- |
| `width`       | `u32` expression    | Minimum field width; never truncates                                                         |
| `places`      | `u32` expression    | Digits after the decimal point                                                               |
| `significant` | `u32` expression    | Significant digits in total                                                                  |
| `limit`       | `u32` expression    | Maximum content length: bytes for `binary`, code points for `text`; truncation appends `...` |
| `group`       | `u32` expression    | Group size: bytes for `binary`, digits for numeric values; single-space separator            |
| `summary`     | —                   | Binary-only: the T-059 placeholder `binary object N (M bytes)`                               |
| `padding`     | `zeros` or `spaces` | Fill character; default `spaces`                                                             |
| `sign`        | `plus` or `space`   | `plus`: force `+` for non-negative; `space`: leading space instead                           |
| `decimal`     | —                   | Fixed-point decimal                                                                          |
| `hexadecimal` | —                   | Hexadecimal                                                                                  |
| `octal`       | —                   | Octal                                                                                        |
| `binary`      | —                   | Binary                                                                                       |
| `scientific`  | —                   | Scientific notation                                                                          |
| `left`        | —                   | Left alignment                                                                               |
| `right`       | —                   | Right alignment                                                                              |
| `center`      | —                   | Center alignment                                                                             |

`places` fixes digits after the decimal point; `significant` fixes the total
number of significant digits and chooses fixed or scientific notation using
the rule under **Numeric representation**. The two are mutually exclusive.

`binary` as a modifier means base 2 for integer values, while the `binary` type
prints hexadecimal (see **Binary and byte output**). Likewise `group` counts
bytes for `binary` values and digits for numeric values, including the integer
`binary` format kind.

`summary` is binary-only and is mutually exclusive with `group` and `limit` in
the same clause. `limit` and `width` may coexist where both apply to a type
(the width is a minimum; the limit is a maximum).

### Numeric representation

Integer values without a format kind are printed in decimal. Floating-point
values without a format kind follow the existing shortest-round-trip rule
documented in `doc/lale.md` ("Float Formatting"): shortest representation that
converts back to the same value, fixed notation for magnitudes from `1e-4`
(inclusive) to `1e16` (exclusive), scientific notation outside that range,
`.0` stripped where the existing rule strips it.

Details fixed by this proposal:

- The shortest-round-trip representation applies only when neither `places`
  nor `significant` is given. When either is given, the value is rounded from
  its exact binary value as specified below.
- Rounding for `places` and `significant` is round-half-to-even on the **exact
  mathematical value** represented by the floating-point value (the exact
  binary rational, including subnormal values; implementations must not flush
  subnormals to zero). It is not computed by first forming the shortest decimal
  round-trip string and rounding that intermediate string, which would
  double-round. Halfway cases are detected exactly against the binary value;
  carries propagate through the decimal digits, including a carry that changes
  the number of integer digits or the exponent.
- A value that rounds to zero keeps the sign of the original value in all
  cases: `-0.0` renders as `-0`, `-0.0` with `places 1` renders as `-0.0`, and
  `-0.001` with `places 1` renders as `-0.0`. A non-negative zero renders
  without a sign unless `sign plus` or `sign space` applies.
- `NaN`, `Infinity`, and `-Infinity` are rendered as those words in every
  mode; `places`, `significant`, `sign`, `group`, and `padding zeros` do not
  alter them. With `width`, they are treated as text with default right
  alignment; explicit `left`/`right`/`center` apply, padding spaces apply,
  while `sign`, `group`, and `padding zeros` are ignored (O3).
- `scientific` writes a mantissa with one digit before the point, `e`, an
  explicit exponent sign, and at least two exponent digits (`1.23e+05`).
  Without `places` or `significant`, `scientific` alone renders zero as
  `0e+00` (with `-` when negative). With explicit `scientific`, zero uses the
  requested mantissa digits: `places P`
  prints `0` plus, when `P > 0`, `.` and `P` zeros, then `e+00` (e.g.
  `0.00e+00` for `places 2`); `significant N` prints `0` plus, when `N > 1`,
  `.` and `N - 1` zeros, then `e+00` (e.g. `0.000e+00` for `significant 4`);
  the sign is retained (`-0.00e+00`).
- `decimal` without `places` and without `significant` uses the
  shortest-round-trip digits in fixed notation, and does not use scientific
  notation.
- `scientific` without `places` and without `significant` uses the
  shortest-round-trip digits in scientific notation.
- `places` without an explicit format kind implies fixed notation (like
  `decimal`). `places` counts digits after the decimal point; `places 0` prints
  no decimal point (`3.6` with `places 0` prints `4`; `-0.001` with `places 0`
  prints `-0`). With `scientific`, `places` counts digits after the decimal
  point of the mantissa (`places 0` prints `1e+05`).
- `significant` without an explicit format kind chooses fixed notation for
  magnitudes from `1e-4` (inclusive) to `1e16` (exclusive), and scientific
  notation outside that range — the same boundary as the existing float
  default. The threshold is applied to the **rounded result**, not the original
  value: a value just below `1e-4` that rounds to `1e-4` uses fixed notation.
  Explicit `decimal` forces fixed notation; explicit `scientific` forces
  scientific notation. In scientific notation `significant` counts the
  mantissa digits (one before the point plus `significant - 1` after); in fixed
  notation it rounds to the requested number of significant digits and pads
  fractional trailing zeros as needed to show them (`1.2` with `significant 4`
  prints `1.200`; `1234.5` with `significant 3` prints `1230`). Trailing
  integer zeros produced by rounding are placeholders; scientific notation is
  the way to display explicit trailing significance inside the integer part.
  Without an explicit format kind, zero is always fixed, never scientific, and
  `significant` does not add fractional zeros to zero: `0` with `significant 4`
  prints `0`, and negative zero prints `-0`.
- `hexadecimal`, `octal`, and `binary` print the absolute magnitude of the
  integer in the chosen base, with a leading `-` for negative signed values
  (sign-magnitude; never two's complement). The magnitude of a negative signed
  integer must be computed without signed overflow, including the minimum
  representable value of every signed integer type (`i8`, `i16`, `i32`, `i64`).
  For example, `-1` as `i32` with `hexadecimal` prints `-1`; `-255` as `i32`
  prints `-FF`; `255` as `u8` prints `FF`; and the `u32` maximum prints
  `FFFFFFFF`. Hex output is always uppercase. No prefix is emitted for any
  integer or binary representation: the user can choose whether to add a
  prefix, and which one, by text concatenation. Byte and binary default output
  are likewise unprefixed (O2, O9).
- Alignment: numbers right, text left. `left`, `right`, and `center` only
  override these defaults.

Normative sequence for finite non-zero floating-point values when `places` or
`significant` is given (special values and zero follow the bullets above):

1. Determine the sign and the exact absolute binary value.
2. Determine the decimal exponent `e` of the exact absolute value by exact
   comparison: `10^e <= |x| < 10^(e+1)`. When `|x|` is exactly `10^k`, the
   exponent is `k` (the power-of-ten boundary belongs to the higher
   exponent). The exponent is determined from the exact binary value, not from
   a rounded decimal representation.
3. Determine the decimal rounding position from the modifier: `places P`
   rounds at `10^-P` in fixed notation and at `10^(e-P)` in scientific
   notation; `significant N` rounds at `10^(e-N+1)`.
4. Round the exact value at that position using round-half-to-even, detecting
   ties exactly against the binary value.
5. Propagate carries through the decimal digits. A carry across a power of ten
   updates the decimal exponent and the rendered digit count.
6. Select the notation: explicit `decimal` or `scientific` wins; otherwise
   `places` is fixed and `significant` uses the rounded result's magnitude
   (`1e-4` inclusive to `1e16` exclusive fixed, scientific outside; zero
   fixed).
7. Render the digits, including required trailing zeros: `places` emits
   exactly `places` fractional digits; `significant` retains the requested
   significant digits in scientific notation and pads fractional zeros as
   needed in fixed notation (except zero, which prints `0`/`-0` as above).
8. Apply grouping, sign, padding, and alignment in the order specified under
   **Width, padding, and signs**: sign counts toward width, zero padding is
   after the sign and outside groups, and alignment spaces are outermost.

All numeric formatting is locale-independent: the decimal separator is always
`.`, the exponent marker is always lowercase `e`, hexadecimal digits are
uppercase, and no locale-specific digit shapes, grouping, radix points, or
number symbols are used. `group` always inserts a single ASCII space.

### Binary and byte output (Option A)

This section supersedes T-059's placeholder as the default representation of a
`binary` value.

- A direct `write`/embedded binary value prints its hexadecimal digits with
  **no prefix and no square brackets**. Each byte is two hex digits and bytes
  appear in written order. With no `group`, there are no separators:
  `write b` prints `0102AF` for bytes `01 02 AF`.
- A binary value inside a composite (composite field, array element, enum payload,
  lexicon value) is printed as a **quoted** hex text value; the enclosing
  composite keeps its T-059 type wrapper. For a `Packet` with field `data`,
  `write p` prints `{"Packet": {"data": "0102AF"}}`. The quotes keep the
  value distinguishable from a number in the JSON-shaped composite output.
- `debug` uses the same formatting rules as `write` and adds its ordinary
  timestamp/type/unit metadata, e.g.
  `DEBUG: b = 0102AF as binary (...)`, where the parentheses elide the
  source-location/timestamp suffix. For a composite field, debug keeps the
  metadata shape: the field wrapper `{"value": "0102AF", "type": "binary"}`
  inside the enclosing type wrapper, e.g. `{"Packet": {"data": {...}}}`.
- `summary` prints the T-059 placeholder `binary object N (M bytes)` instead.
  Only `summary` values participate in the per-operation label counter and
  content-based dedup; full-hex values do not participate, and no warning is
  emitted for mixed output.
- `limit N` and `group N` apply to this representation as described below.
- `byte` renders as two hex digits **without the `0x` prefix** at top level:
  `write a` for byte `0x50` prints `50`. Inside a composite, a `byte` field is
  **quoted** like binary hex (`{"P": {"a": "50"}}`) so it cannot be read as a
  decimal number. The literal syntax remains `0x[50]`. `debug` adds the type
  metadata (`50 as byte`; in a composite field, value `"50"` and type
  `"byte"`).
- Hex literals accept lower case, upper case, and mixed case for `byte`,
  `binary`, and numeric hex literals. **All output formatting is uppercase**
  for `byte`, `binary`, and hex values (O9).
- Empty binary default output prints no characters (an empty line for
  `write`). `limit 0` has the same empty result for empty content and prints
  `...` for non-empty content (O10).
- Binary allows `width` as a minimum field width, because `limit` controls the
  maximum content length: the two are complementary, not competing. `width`
  counts the final rendered characters, including group spaces and `...`;
  default alignment is right. `padding zeros` is rejected for binary; only
  `padding spaces` and `left`/`right`/`center` are available (O6).
- Inside a composite, the default binary hex representation is quoted while
  the `summary` placeholder is unquoted (O11); see **`summary`**.

Composite output (including the `{"TypeName": {...}}` wrapper, unquoted
`summary` placeholders, enum `VariantName(...)` forms, and debug metadata) is
human-readable and JSON-shaped in its wrappers and quoted fields, but it is not
guaranteed to be valid JSON and is not a serialization or round-trip format.
`as text` on a composite exposes this same representation.

### `limit`

`limit N` sets a maximum content length. It applies to `binary` (N bytes) and
`text` (N code points). It is a bounded unitless `u32` operand. A limit larger
than the content prints the whole value without dots.

When truncation occurs, ASCII `...` is appended with no separating space; the
three dots are not counted toward the limit. `limit` applies before `group`.

```lale
// b has 6 bytes: 01 02 03 04 05 06
write b format limit 5               // 0102030405...
write b format limit 5, group 2      // 0102 0304 05...
write b format limit 6               // 010203040506 (no dots)

// b has 5 bytes
write b format limit 5               // 0102030405 (no dots)
```

The same rules apply to `text`: the limit counts code points, truncation appends
`...`, and `limit` precedes `width` where both apply. The `limit` and `width`
interaction is: limit truncates content and adds `...`, then width pads the
final rendered value to its minimum; the `...` is part of the rendered value.

`limit 0` prints empty output when the content is empty (as for an empty text
or binary) and prints `...` when the content is non-empty. An empty binary with
no `limit` also prints empty output (O10).

### `group`

`group N` inserts a single space between groups of N natural units:

- for `binary`, N **bytes**, grouped left-to-right: with bytes
  `01 02 03 04 05 06`, `group 2` gives `0102 0304 0506`;
- for numeric values, N **digits**: the integer part is grouped right-to-left;
  for floating-point values, the fractional part is grouped separately
  left-to-right from the decimal point; the sign and decimal point are not
  counted as part of a group. Exponents are not grouped. In scientific notation
  only the fractional part of the mantissa is grouped (left-to-right); the
  mantissa's single integer digit and the exponent are unaffected.

The separator is always one space; no locale is involved (see the
locale-independence rule under **Numeric representation**). Grouping is after
`limit` and before padding/alignment. A constant `group` operand of 0 is a
compile error; a computed value of 0 is a run-time error. (A negative literal
is already rejected by the `u32` operand type.)

Grouping applies to integer format kinds (`hexadecimal`, `octal`, `binary`)
as digit groups with the same right-to-left integer-part direction; `byte` and
`text` reject `group` as a compile error.

Grouping order with `places`: `places` fixes the digits after the decimal
point; those fractional digits are grouped left-to-right from the decimal
point, after rounding to `places`. Group separators are counted as part of the
rendered width.

Grouping with `significant`: round to the requested number of significant
digits first, let `significant` choose the fixed or scientific representation,
and then group the resulting digits: integer part right-to-left, fractional part
left-to-right from the decimal point; in scientific notation only the mantissa
fraction is grouped and the exponent is not. Group separators are inserted
after rounding and do not count as significant digits.

Zero padding is applied **after** grouping and **outside** the groups. Padding
zeros are not part of the content and therefore do not participate in grouping;
group separators do count toward the width, but because padding is computed from
the already-grouped rendered value, the field still has exactly the requested
width. For example, `1234` with `width 8`, `padding zeros`, and `group 3` is
`0001 234` (8 characters), not `0 001 234`. With a sign, the sign leads, zero
padding follows it, and the groups come after the zeros: `-1234` with `width 8`,
`padding zeros`, and `group 3` is `-001 234`. Alignment spaces are outer padding
and group separators are internal; `left`/`right`/`center` therefore follow the
same rule (O8).

### `summary`

`summary` is binary-only. It prints the T-059 placeholder
`binary object N (M bytes)` with per-operation first-encounter numbering and
content-based dedup. An operation is one top-level `write`, `write inline`, or
`debug` statement, or one standalone `as text format summary` conversion
evaluated outside such a statement. Each print statement has one counter
shared by every summary conversion in its value expression or template slots;
a standalone conversion has its own counter. An empty binary prints
`binary object N (0 bytes)`. It is a compile error on `byte`, `text`,
integers, collections without a binary value, and composites with no binary
embedded value. `summary` is mutually exclusive with `group` and `limit` in the
same format clause (even when a composite contains both binary and text/numeric
attributes).

The placeholder is treated as text for layout: its rendered characters count
toward `width`, and `padding spaces` and `left`/`right`/`center` apply (default
alignment is right as a binary representation); `padding zeros`, `sign`,
`places`, `significant`, and format kinds remain rejected. Labels are assigned
in first-encounter order within the operation; full-hex values do not
participate, no warning is emitted for mixed output, and a text result produced
by a standalone `as text format summary` keeps its labels frozen and never
participates in a later print's bookkeeping. For example, two summary
conversions of different binaries in one `write` receive labels 1 and 2 from
that statement's single counter; a standalone conversion starts at 1 and
printing its result later does not consume or renumber a print counter.

The T-059 summary placeholder stays **unquoted** inside a composite (O11
resolved):

```lale
type Packet
    data as binary
end type
type TextPacket
    data as text
end type

var p as Packet = Packet(0x[01020304])
var t as TextPacket = TextPacket("binary object 1 (4 bytes)")

write p                     // {"Packet": {"data": "01020304"}}   (default binary hex is quoted)
write p format summary      // {"Packet": {"data": binary object 1 (4 bytes)}}
write t                     // {"TextPacket": {"data": "binary object 1 (4 bytes)"}}
// The unquoted placeholder keeps T-059's distinction from a text value of the
// same spelling in values-only write output.

debug p format summary      // DEBUG: p = {"Packet": {"data": {"value": binary object 1 (4 bytes), "type": "binary"}}} as Packet (...)
write p format limit 3      // {"Packet": {"data": "010203..."}}
```

### Composite formatting clauses

A format clause on a composite is applied recursively: try each modifier on
every embedded value (composite fields, array elements, enum payloads, optional
payloads, and lexicon values). `width`, alignment, and `limit` apply to the
embedded value's text content before composite quoting; quotation marks added
by composite rendering (and the enclosing type wrapper or debug metadata) are
not counted toward an embedded field's `width` or `limit`. A modifier that does not apply to a particular
embedded value is ignored for that value; the compiler tracks, per modifier
value (`padding zeros` is distinct from `padding spaces`), whether at least one
embedded value accepted it. If a modifier applies to no embedded value anywhere
in the composite, it is a compile-time error. Format kinds are modifiers and
follow the same recursive rule: a format kind applies to applicable embedded
numeric values, and is a compile error if no embedded value accepts it.

Lexicons are statically homogeneous: `lexicon of text to T` fixes the declared
value type `T` at compile time, and entry presence is the only runtime
variable. Format-clause applicability is checked against `T` exactly as for an
array; an empty lexicon still has type `T`, and dynamic insertion or removal
never introduces runtime type applicability checks. A modifier not accepted by
`T` is a compile error even when the lexicon is empty; no runtime check for
"no entry accepted the modifier" is needed or performed.

Examples:

- `summary` on a composite applies to its binary fields and is ignored for its
  non-binary fields; if the composite has no binary field, it is an error.
- `byte` fields are quoted in composite output like binary hex
  (`{"P": {"a": "50"}}`); top-level `write` of a byte remains unquoted
  `50`.
- `limit 5` on a composite with a text field and a binary field applies 5 code
  points to the text field and 5 bytes to the binary field.
- `group 2` applies 2-byte groups to binary fields and 2-digit groups to numeric
  fields; if neither kind is present, it is an error.
- `hexadecimal, group 2` applies to integer fields (including `group` in digit
  groups) and is ignored for non-integer fields; `scientific` applies only to
  float fields. If no embedded value accepts the format kind, it is an error.
- A modifier that applies to no attribute, including `summary` on a composite
  without binary, is a compile-time error.

Composite modifier operands are evaluated **once per clause** (O12 resolved).
For example:

```lale
type Pair
    a as binary
    b as binary
end type
var p as Pair = Pair(0x[0102], 0x[0304])

var calls as u32 = 0
fn next_limit() returns u32
    calls = calls + 1 as u32
    return calls
end fn

write p format limit next_limit()
```

`next_limit()` runs once and both fields use limit 1, giving
`{"Pair": {"a": "01...", "b": "03..."}}` with `calls == 1`. Evaluating per
applicable attribute would call it twice and could give the two fields different
limits; that behavior is rejected. The same once-per-clause rule applies to
nested containers.

### Width, padding, and signs

`width` is a minimum width; values are never truncated by `width`. A negative
numeric value always prints its `-` sign. The sign counts towards the width,
and zero padding is placed after the sign:

```lale
write "{value as text format sign plus, width 4, padding zeros}"   // -42 -> "-042", 42 -> "+042"
```

`sign space` uses the leading field position for a space on non-negative
values; zero padding follows that sign position: `42` with
`sign space, width 4, padding zeros` is `" 042"` (and `-42` is `-042`).

`padding zeros` is valid only for numeric types with right alignment. With
`scientific`, the sign is the leading character of the field and zero padding
fills between the sign and the mantissa. Any other combination of
`padding zeros` with a non-numeric value, or with `left` or `center` alignment,
is a compiler error. In a composite, if `padding zeros` applies to any numeric
embedded value and the clause has `left` or `center` alignment, it is a compile
error.

`padding spaces` is valid for all formattable types. For `binary`,
`padding zeros`, `sign`, `places`, `significant`, and numeric format kinds are
compile errors; `width`, `padding spaces`, and the alignment modifiers are
available, with default alignment right (O6). `center` is an alignment
modifier: for odd padding, the left side gets the remainder —
`left = ceil((width - len) / 2)`, `right = floor((width - len) / 2)` (O7). For
example, `width 6` for a 3-character value pads with two spaces on the left
and one on the right.

`limit` and `width` may coexist for every type where both apply, including
`binary`: `limit` truncates the content and appends `...`, then `width` pads
the final rendered value to its minimum. The three dots and group separators
are part of the rendered value for width counting.

### Width of text values (Unicode)

For `text` values, `width` and `limit` count **code points** (the unit of
`.chars`), not bytes and not terminal display cells. Padding is inserted as
spaces, or as `zeros` where permitted. Two common mismatches are:

- **Double-width CJK characters:** `中` is one code point but typically occupies
  two terminal columns. A width counted in code points treats it as one column,
  so a column of `中` looks wider than a column of ASCII letters.
- **Combining marks:** `e` followed by U+0301 (combining acute) is two code
  points but one visible glyph (`é`). Counting code points treats it as two,
  while the terminal renders it with the width of one base glyph; combining
  marks occupy no column of their own.

Emoji and other East Asian wide characters have the same mismatch. Lale does not
model display width; a table aligned by code points may not look aligned with
combining marks or double-width characters, and that is accepted (O4).

### Type and modifier matrix

| Category                           | width / alignment                                                                   | `padding`                  | `sign`             | `places`/`significant` | `limit`                             | `group`                                | `summary`                            | format kinds                        |
| ---------------------------------- | ----------------------------------------------------------------------------------- | -------------------------- | ------------------ | ---------------------- | ----------------------------------- | -------------------------------------- | ------------------------------------ | ----------------------------------- |
| signed integers                    | yes (`left`/`right`/`center`)                                                       | spaces, zeros              | yes                | no                     | no                                  | yes (digits)                           | no                                   | decimal, hexadecimal, octal, binary |
| unsigned integers                  | yes (`left`/`right`/`center`)                                                       | spaces, zeros              | no                 | no                     | no                                  | yes (digits)                           | no                                   | decimal, hexadecimal, octal, binary |
| floats                             | yes (`left`/`right`/`center`)                                                       | spaces, zeros              | yes                | yes                    | no                                  | yes (digits)                           | no                                   | decimal, scientific                 |
| `bool`                             | yes (`left`/`right`/`center`)                                                       | spaces                     | no                 | no                     | no                                  | no                                     | no                                   | no                                  |
| `char`                             | yes (`left`/`right`/`center`)                                                       | spaces                     | no                 | no                     | no                                  | no                                     | no                                   | no                                  |
| `byte`                             | yes (`left`/`right`/`center`)                                                       | spaces                     | no                 | no                     | no                                  | no                                     | no                                   | no                                  |
| `text`                             | yes (`left`/`right`/`center`)                                                       | spaces                     | no                 | no                     | yes (code points)                   | no                                     | no                                   | no                                  |
| `pointer`                          | debug-only (`left`/`right`/`center`)                                                | spaces (debug-only)        | no                 | no                     | no                                  | no                                     | no                                   | no                                  |
| references                         | yes (target rules)                                                                  | per target                 | per target         | per target             | per target                          | per target                             | per target                           | per target                          |
| `binary`                           | yes (`left`/`right`/`center`; default right; `width` counts rendered chars)         | spaces only                | no                 | no                     | yes (bytes)                         | yes (bytes)                            | yes (exclusive with `limit`/`group`) | no                                  |
| optional values                    | per payload; absent `nothing` renders as text                                       | per payload; absent spaces | per payload        | per payload            | per payload text/binary             | per payload binary/numeric             | per payload binary                   | per payload numeric                 |
| composite types, enums, containers | per embedded value; a modifier with no applicable embedded value is a compile error | per embedded value         | per embedded value | per embedded value     | per applicable embedded text/binary | per applicable embedded binary/numeric | per embedded binary                  | per embedded numeric                |

Default alignment: integers, floats, `byte`, `binary`, and pointers
(debug-only) right; `text`, `bool`, and `char` left. References follow their
target; optional values follow their payload; absent `nothing` is left-aligned
as text.

`bool` renders as `true`/`false`; `char` as the character itself; `byte` as two
uppercase hex digits without a `0x` prefix at top level and quoted inside
composites (`{"a": "50"}`); `binary` as the default hex representation
described in **Binary and byte output**; references render their target's
representation. `pointer` is debug-only: only the `debug` statement renders
its address (`0x` + uppercase hex; null `0x0`; natural width, no leading
zeroes; width is architecture- and runtime-dependent). `pointer` has no format
kinds and is not formattable via `write`/`as text`. Consequently an optional
whose payload is `pointer`, a reference to a `pointer`, or a composite
contains a `pointer` field is also a `write`/`as text`/slot compile error;
`debug` may render the pointer address in those values. In `debug`, a pointer
renders as its address (`0x...`); inside a composite the debug field shape is
`{"value": "0x1234", "type": "pointer"}` (the actual address is
runtime-dependent). A present optional pointer renders its address with
optional metadata (`pointer?`); an absent optional pointer renders `nothing`
with the same optional metadata. A reference to a pointer reads through and
uses the same representation. Pointer format modifiers in these contexts are
limited to `width`, alignment, and `padding spaces`.

Optional modifier applicability is static, from the payload type: a modifier
accepted by the payload applies to a present payload and is ignored for an
absent value, except `width`, alignment, and `padding spaces`, which always
apply to the absent text `nothing`. `limit` applies to `nothing` only when
`limit` is statically applicable to the payload type (`text` or `binary`); an
optional integer rejects `limit`. An absent optional is always limited as text,
counting code points, regardless of the payload's normal limit unit: a present
optional `binary` limits bytes, while absent `nothing` limits code points.
Present values follow payload alignment and absent `nothing` is left-aligned as
text, so a mixed optional column may jitter (for example present `i32` values
right-aligned while absent `nothing` is left-aligned); this is intentional.
Nested optionals follow the same rule layer by layer.

A format clause on a composite applies each modifier to all embedded values it
applies to and requires at least one applicable embedded value per modifier;
see **Composite formatting clauses**. `summary` cannot share a clause with
`limit` or `group` at all, including on composites.

### Units

A numeric value that carries a unit may be formatted; the unit is not emitted.
`width`, `places`, `significant`, `limit`, and `group` must be unitless, and a
unit-bearing operand is a compile error in those positions. `#unit of` is the
only way to print a unit.

### Run-time values of width, places, significant, limit, and group

Types are compile-checked; values are not. Operands are `u32`, so a negative
computed value cannot arise; a constant negative literal is rejected at compile
time because it cannot be typed `u32` (see **Modifier operands**). A computed
`group` value of 0, or a computed `significant` value of 0, is a run-time error,
not a silent clamp to zero. A computed `width`, `places`, `significant`, or
`group` value is not capped; large binary or composite outputs, grouping, and
`summary` bookkeeping may also require substantial resources. Implementations
may reject requests exceeding available resources. Such failures are normal
run-time errors, reported through the normal error mechanism, not compile-time
diagnostics, and implementations must never silently clamp or reduce requested
precision or width. `limit` caps the content work and allocation to its
requested prefix rather than formatting the full value and slicing it.

### Text literals, slots, and escaping

`{` already begins a slot in every text literal, single and triple-quoted.
This proposal adds only the escape:

- `\{` produces a literal `{`. Currently a parse error, now valid.
- `\}` produces a literal `}`. Allowed for symmetry, and harmless.
- An unescaped `}` inside text stays valid and produces `}` exactly as it does
  today. It does not become an error. This keeps existing literals such as
  `"a}b"` working.

The escape is handled by the existing escape expansion used for `\n`, `\t`,
`\"`, in both single and triple-quoted literals.

A typed literal in a slot is permitted:

```lale
write "{42 as i32 format width 6}"
```

A bare `42` is not a valid expression, as elsewhere in Lale; the example must
carry a type.

Nested slots (a text literal inside a slot expression that itself contains a
slot) are a compiler error.

### Statements

`write` appends a line break; `write inline` suppresses it. This is already
defined by Lale and is not part of this proposal. `write`, `write inline`, and
`debug` accept an optional `format` clause after their value expression; the
clause follows the same modifier grammar and type/applicability rules as every
other format clause, except that pointer-bearing values (raw pointers,
optionals containing pointers, references to pointers, and composites
containing pointer fields) are accepted only by `debug`. `debug` adds its usual
timestamp/type/unit metadata after the formatted value; it does not change the
binary/byte default representation. A raw `pointer` is renderable only through
`debug` (and only in a debug build, since `--release` does not compile `debug`
statements); `write p` and `p as text` are compile errors whose diagnostic
suggests `debug p` as the debug-build alternative.

`warn`, `alert`, and `log` accept an expression, typically a text template, so
formatting embedded in a slot (`warn "Ratio: {ratio format places 2}"`) is
allowed exactly as it is in a `write` template. They do not accept a
statement-level format clause; to format a non-template value, use `as text` or
a slot (O14).

## Grammar

```pest
// Pest rules follow the naming and style of src/grammar/lale.pest.
embedded_value = { "{" ~ os ~ expression ~ os ~ "}" }

format_clause = {
    "format" ~ !identifier_continue ~ ms_ln ~
    modifier ~ (os_ln ~ "," ~ os_ln ~ modifier)*
}
modifier = _{
    ("width" ~ !identifier_continue ~ ms_ln ~ bounded_expression) |
    ("places" ~ !identifier_continue ~ ms_ln ~ bounded_expression) |
    ("significant" ~ !identifier_continue ~ ms_ln ~ bounded_expression) |
    ("limit" ~ !identifier_continue ~ ms_ln ~ bounded_expression) |
    ("group" ~ !identifier_continue ~ ms_ln ~ bounded_expression) |
    ("summary" ~ !identifier_continue) |
    ("padding" ~ !identifier_continue ~ ms_ln ~
        (("zeros" ~ !identifier_continue) | ("spaces" ~ !identifier_continue))) |
    ("sign" ~ !identifier_continue ~ ms_ln ~
        (("plus" ~ !identifier_continue) | ("space" ~ !identifier_continue))) |
    ("left" ~ !identifier_continue) |
    ("right" ~ !identifier_continue) |
    ("center" ~ !identifier_continue) |
    format_kind
}
format_kind = _{
    ("decimal" ~ !identifier_continue) |
    ("hexadecimal" ~ !identifier_continue) |
    ("octal" ~ !identifier_continue) |
    ("binary" ~ !identifier_continue) |
    ("scientific" ~ !identifier_continue)
}
// A bounded expression is a numeric/char/bool literal, identifier, call, or
// parenthesised expression; member access and indexing require parentheses.
// `primary` also matches forms such as `nothing`, lexicon literals, and
// `allocate`, which semantic checks reject in modifier position.
bounded_expression = _{
    primary | ("(" ~ os ~ expression ~ os ~ ")")
}

// Existing output statements already use `expression`; the proposed
// `format_clause` in `expression` supplies the optional statement-level
// clause for `write`, `write inline`, and `debug`.
stdout = { statement_comments ~ (write_inline | write) ~ ms ~ expression ~ (info)? }
debug_output = { statement_comments ~ debug_stmt ~ ms ~ expression ~ (info)? }
```

The precedence chain is given under **Precedence**.

`format`, all modifier names, and all format kinds are contextual words, not
reserved keywords. They are recognised only in modifier position, guarded
against being the prefix of a longer identifier (`!identifier_continue`), in
the style already used for `filled` and `element`. The guard applies to every
modifier keyword (`summary`, `limit`, `group`, `padding`, `center`, `width`,
`places`, `significant`, `sign`, `left`, `right`, and the format kinds).
`binary` is also a built-in type name and `left`, `right`, `width` are valid
identifiers elsewhere; none of them is affected. The `binary` modifier means
base 2 for integer values, while the `binary` type prints hexadecimal.

The collision that existed in revision 2 — `with` serving both as the format
clause keyword and as the filler of `loop over ... with key and val` and
`filled with expr` — is removed by renaming the clause keyword to `format`.
Those constructs are unchanged.

## Compile-time checks

- Format clause in an unsupported position: outside `as text`, outside a slot,
  outside a `write`/`write inline`/`debug` value expression, in a nested
  subexpression of a slot or write/debug value expression unless the operand is
  explicitly converted with `as text`, or after `as` to a type other than
  `text`.
- Second clause on the same operand, including through parentheses or a
  statement-level clause combined with an expression-level clause.
- Duplicate modifier; more than one format kind, alignment, `padding`, `sign`;
  both `places` and `significant`; `summary` together with `group` or `limit`.
- Format kind or modifier that does not apply to the value's type, per the
  matrix; for a composite or optional, a modifier that applies to no embedded
  or payload value. Format kinds recurse like other modifiers and error only if
  no embedded/payload value accepts them.
- `padding zeros` on a non-numeric value (including `text`, `bool`, `char`,
  `byte`, `binary`, pointers, and references or optionals with non-numeric
  targets/payloads), or with `left` or `center` alignment.
- `places` or `significant` on a non-floating-point value.
- `sign` on an unsigned integer, `text`, `bool`, `char`, `byte`, `binary`,
  pointer, or reference/optional whose target/payload is not a signed numeric
  type. A signed numeric value with a unit is allowed.
- Format kind on a type that has none; on a composite or optional it is an error
  only if no embedded/payload value accepts it.
- Operand to `width`, `places`, `significant`, `limit`, or `group` whose type is
  not `u32`, or that is unit-bearing (including signed integers, wider or
  narrower integers, `byte`, and `text`). A constant negative literal is
  included.
- Constant `group 0` or constant `significant 0`.
- `limit` on an optional whose payload type is not `text` or `binary` (for
  example `optional i32`); optional applicability is static from the payload
  type.
- Rendering a raw `pointer`, an optional whose payload is `pointer`, a
  reference to a `pointer`, or a composite with a `pointer` field through
  `write`, `write inline`, `as text`, or a text-literal slot; pointer addresses
  are rendered only by `debug`. The diagnostic suggests `debug p` as the
  debug-build alternative.
- `summary`, `limit`, or `group` on a type to which it does not apply (for
  example `summary` on a composite with no binary value, or `group` on `byte` or
  `text`); `group` is allowed on integers, including with the `hexadecimal`,
  `octal`, and `binary` format kinds.
- Nested slots.

## Diagnostics

`{a + b as text format width 6}` parses as `a + ((b as text) format width 6)`
and reports a type error at `a + ...`, which is not where the author looked.
The diagnostic should point at the operand that was converted and suggest
parenthesising the subexpression, with a hint such as
"Did you mean `(a + b) as text format width 6`?". This is the one position
where precedence is visible to the author.

For a raw `pointer` in a non-debug rendering position, the diagnostic hint is
"`pointer` values are printed with `debug`, e.g. `debug p` (available in a
debug build)".

## Implementation boundary

- The conversion and the clause are lowered to a runtime helper pair, in the
  style of the existing `__lale_*_to_str_*` hooks: one entry per value
  category, taking the value, the format kind, and the computed parameters,
  and returning a newly allocated `text`. The exact ABI names belong to the
  ABI appendix. Binary/byte formatting needs helpers for default hex, `group`,
  `limit`, `summary`/dedup, and the `...` truncation marker.
- The interpreter and any future AOT backend must produce byte-identical
  output for every combination in the matrix, except values whose representation
  exposes runtime addresses. Pointer representations show the actual runtime
  address, which is backend- and run-dependent, so they are exempt from
  cross-backend address equality; `debug` pointer output asserts the
  representation format (including null `0x0`), not a specific non-null
  address. This pointer-address
  exemption must also be carried into T-002's interpreter/AOT parity acceptance
  criteria. The numeric rules above are the parity contract; the default float
  representation is the existing one in `doc/lale.md`.
- Runtime errors (invalid computed parameters such as `group 0` or
  `significant 0`, allocation failure during output) surface through the normal
  error mechanism, with the error stack of the program, not as a panic in the
  runtime.
- Formatting atomicity: before emitting any output, `write`/`write inline`/
  `debug` complete the formatting of every value belonging to the statement
  into fully-owned text. If formatting fails at any point, the statement
  produces no partial output; temporaries are freed and the error is
  propagated through the normal error stack. This covers formatting failures,
  not transactional rollback of an underlying output operation.
- The AST/parser work touches `lale.pest` (`character` for `\{` and `\}`;
  `expression` and the new `format_clause`, `modifier`, `format_kind`, and
  `bounded_expression` rules), `write`/`debug` output rules, and the Pratt
  parser in `src/ast/expr_parser.rs`, plus `expand_escapes`.
- The semantic work adds the `as text` conversion to the type validator, the
  modifier matrix, and composite modifier bookkeeping as checks of their own.
- The default binary/hex lowering replaces the T-059 placeholder path; the
  placeholder path remains for `summary`.
- Implementation may be staged: core conversion and numeric formatting first,
  then composite/recursive formatting, then binary/byte output and `summary`
  deduplication. All stages share the same IR and runtime contract and must be
  complete before the LDP is considered implemented.

## Consequences

- `as text` becomes available to users beyond output, in any expression.
- Text literals gain two escape sequences (`\{` and `\}`); existing literals
  keep working.
- The grammar gains one contextual keyword `format`, one postfix step, and
  contextual recognition of all modifier words and format kinds.
- Default output of `binary` changes from the T-059 placeholder to hex digits;
  the placeholder remains available through `summary`. Default output of
  `byte` loses its `0x` prefix. Other primitive defaults are unchanged.
- Binary values in composites are quoted by default; composite format clauses
  apply modifiers to applicable embedded values with bookkeeping.
- Composite rendering remains a human-readable, JSON-shaped representation in
  its type wrappers and quoted fields (enum payloads use `VariantName(...)`),
  not guaranteed valid JSON and not a serialization or round-trip format.
- Raw `pointer` values are renderable only through `debug`, which is not
  compiled in release builds. Address exposure can disclose address information
  and weaken address-space layout randomisation, so this limits the exposure to
  development diagnostics; debug logs may still contain addresses and should be
  treated as potentially sensitive.
- Observable-output migration: programs and tests that depend on the T-059
  `binary` placeholder or on `byte`'s old `0x` prefix change their output; use
  `summary` for the placeholder and the unprefixed `byte` form otherwise.
- Technical debt: the precedence diagnostic (`{a + b as text format width 6}`)
  reports the type error at `a + ...` rather than at the converted operand, by
  design. This is accepted for 1.0.0; a future improvement would anchor the
  error at the subexpression the author meant to convert.
- The effort estimate for T-002 grows: the conversion, binary/byte output,
  and the runtime helpers must be written, not merely wired up.

## Acceptance criteria

- Grammar tests: clause after `as text`, clause in a slot, clause on
  `write`/`write inline`/`debug`, clause rejected outside allowed positions
  (including nested subexpressions without `as text`), second clause rejected,
  empty list rejected, all modifier words and format kinds usable as
  identifiers, `loop over ... with key and val` and `filled with expr`
  unchanged.
- Open-point tests (O1–O14, see **Resolved decisions**): `significant`
  rejected on integers; no prefix emitted and uppercase output; mixed-case
  literals accepted; `NaN`/`Infinity` width handling; code-point width with
  double-width and combining characters; `center` remainder on the left; empty
  binary and `limit 0`; `binary as text` parity with `write`/`debug`;
  formatting inside `warn`/`alert`/`log` template slots; composite `as text`
  matching the `write` default (including the `{"TypeName": {...}}` wrapper);
  fractional and scientific grouping with separators counted toward width and
  zero padding outside the groups; unquoted `summary` placeholder; composite
  modifier operands evaluated once per clause.
- Precedence tests: the three examples in the Precedence section, including
  the diagnosed type error and its hint.
- Matrix tests: at least one allowed and one rejected combination per row,
  including pointers, references (target rules), optional values, and format
  kinds on composites/optionals.
- Binary/byte tests: default binary hex has no prefix/brackets; composite
  binary is quoted inside the type wrapper; `summary` prints the T-059
  placeholder unquoted, only summary values participate in label/dedup,
  numbering resets per operation, and a standalone `as text format summary`
  freezes labels; two summary conversions in one `write` share that statement's
  counter (labels 1 and 2 for different contents); nested composites with
  repeated identical binary values and deduplication through references share
  labels within one operation; deep nesting shares the enclosing print's
  counter and assigns the same label to the same binary content across
  different nesting depths; `summary` width/alignment counts placeholder
  characters; byte prints without `0x` at top level and byte fields are quoted
  in composites; `group` groups bytes; `limit` uses bytes, appends `...`, and
  does not count the dots; `limit 5, group 2` matches the example; `debug` adds
  metadata to formatted output.
- `limit` text tests: code-point counting, truncation marker, and `limit` plus
  `width` minimum/maximum interaction.
- Composite tests: recursive application, format kinds applied to applicable
  embedded numeric values, ignore inapplicable attributes, bookkeeping per full
  modifier value, and compile-time error when a modifier applies to no embedded
  value. Quoting tests verify that `width` and `limit` apply to embedded text
  content before quotation marks and wrappers are added.
- Dynamic parameter tests: non-`u32` operand rejected at compile time, constant
  negative literal rejected, constant `significant 0` and constant `group 0`
  rejected (including `group (4 - 4)`); computed `significant 0`, computed
  `group 0`, and `group (a - a)` rejected at run time; large width at run
  time.
- Numeric tests: exact halfway cases based on the stored binary value and
  round-half-to-even, carry propagation into a new digit/exponent, rounding
  crossing a notation threshold, positive and negative zero with `significant`
  and `places`, subnormal values, extremely large fixed output, `-0.0` and
  `-0.001` with `places 1` keeping the sign, `NaN`/`±Infinity` with
  `group`/alignment, `places 0`, `places` fixed default, `scientific` mantissa
  `places`/`significant`, `significant` fixed/scientific threshold and
  fractional padding, scientific spelling, sign-magnitude hex/octal/binary of
  negative values including the minimum of `i8`/`i16`/`i32`/`i64`, `significant`
  versus `places`.
- Optional tests: present payload rendering, absent `nothing`, static payload
  applicability, nested optionals, width on `nothing` as text, `limit` on
  optional text/binary accepted and on optional integer rejected; absent
  optional `binary` limits `nothing` as code points, while present limits
  bytes; mixed present/absent alignment jitter is verified (present payload
  alignment, absent `nothing` left-aligned).
- Combined optional/composite test: a composite with `i32?`, `text?`, and
  `binary?` fields formatted with one `limit` compiles because text/binary
  payloads accept it; at runtime the present integer is not truncated, present
  text is limited in code points, present binary in bytes; absent optional
  text/binary render `nothing` and are limited as text, while an absent optional
  integer renders `nothing` without applying `limit`. A composite with only
  optional integers rejects `limit` at compile time.
- Lexicon tests: empty and dynamically populated `lexicon of text to T` use
  static applicability from `T`; e.g. `lexicon of text to i32` accepts
  `hexadecimal` while `lexicon of text to text` rejects it even when empty.
- Reference/pointer tests: reference read-through with target modifiers;
  pointer `as text`/`write`/slot rendering, optional-of-pointer, reference-to-
  pointer, and composite-with-pointer-field rendering are compile errors with a
  `debug p` hint; `debug p` renders `0x` uppercase hex with null `0x0`, natural
  width/no leading zeroes, accepts `width`/alignment/`padding spaces` but no
  format kinds; `debug` renders a pointer inside an optional, reference, and
  composite (present optional address, absent optional `nothing`, composite
  field `{"value": "0x...", "type": "pointer"}`), applying pointer
  modifiers consistently; release build omits `debug`; `debug` pointer output
  asserts representation format, not a specific non-null address.
- Locale tests: identical numeric output under different process locales
  (decimal point `.`, exponent `e`, uppercase hex, ASCII group space).
- Resource tests: resource-exhausting `width`/`places`/`significant`/`group`
  requests, large binary or composite outputs, and `summary` bookkeeping fail
  through the normal runtime error mechanism, never by silent clamping or
  precision reduction.
- Formatting atomicity tests: in `write`, `write inline`, and `debug`, cause a
  formatting failure after an earlier value or template slot has formatted
  successfully (for example a second slot with computed `group 0`). Verify the
  failing statement emits no output belonging to it, all formatting temporaries
  are released, and the error reaches the normal error stack. Include a computed
  invalid parameter and, where practical, an allocation failure. This does not
  test rollback of an underlying output operation that itself fails.
- Composite `as text` tests: exactly the same values-only representation as the
  corresponding unformatted `write` operation, including quotation and escaping
  of quotes, backslashes, and control characters in text fields.
- Enum rendering tests: zero-argument variant renders bare; one-field payload
  keeps parentheses; multi-field payload uses comma-and-space separation;
  `text`/`binary`/`byte` payloads are quoted; nested composite payloads keep
  their type wrapper; modifiers recurse to applicable payload fields; `as text`
  and `write` produce identical values-only enum output.
- Clause-position tests: nested clause without `as text` rejected; direct
  `warn`/`alert`/`log` statement clause rejected; slot formatting allowed.
- Padding/sign tests: `padding zeros` rejected with `left` and `center`;
  `padding zeros` on composite with only text rejected; `sign` allowed on
  signed numeric values with units.
- Unicode width test: a text value with a combining mark is padded by code
  points.
- Unit test: unit-bearing numeric values format with the unit omitted (including
  `sign`); unit-bearing modifier operands to `width`/`places`/`significant`/
  `limit`/`group` are rejected.
- Regression test: existing default output of non-binary primitives is
  unchanged; binary/byte default changes are covered separately.
- Interpreter/AOT parity is part of the T-002 acceptance, not of this LDP's
  own test set; T-002's parity criteria must carry the pointer-address
  exception (address-independent values compare byte-for-byte; pointer output
  compares representation format, not a specific non-null address).

## Alternatives considered

- **Format text interpreted at run time.** Rejected: it reintroduces
  format-string injection and requires a second parser in the runtime.
- **A `.format(...)` method-style form.** Rejected: Lale has no method-call
  syntax.
- **`with` as the clause keyword.** Rejected in revision 3: it collides with
  `loop over ... with key and val` and `filled with expr`, both of which use
  `with` followed by a non-modifier word.
- **`formatting` as the clause keyword.** Rejected as unnecessarily long.
- **Modifiers before the value, separated by `:`.** Rejected in favour of
  expression-first syntax; the earlier form was a workaround for keyword
  ambiguity.
- **A `general` format kind.** Deferred; the default shortest-round-trip
  representation covers the common case.
- **Arbitrary fill character (`padding '-'`).** Deferred; the syntax is
  key-with-value, so a later extension does not change the grammar.
- **Format kind as a run-time value.** Rejected: choosing between decimal and
  hexadecimal at run time is two branches, not a type-system feature.
- **Translation catalogues containing templates.** Rejected: catalogues carry
  text only; formatting is written in code.
- **Significant digits folded into `places`.** Rejected: `places` always counts
  digits after the decimal point; `significant` is a separate modifier.
- **Keeping the T-059 placeholder as the default for `binary`.** Rejected in
  revision 4: the default should be useful hex output; the placeholder remains
  available through `summary`.
- **Keeping `0x` in byte output.** Rejected in revision 4: removing the prefix
  later is a breaking change; users who want a prefix can add one in text.
- **Limiting binary in hex digits.** Rejected in revision 4: bytes are the
  natural binary unit and avoid odd-nibble limits.
- **Two's-complement hex for negative signed integers.** Rejected in revision
  12: output would depend on type width and conflict with sign-magnitude
  decimal/sign handling; sign-magnitude is used instead.
- **Implicit conversion for nested clauses.** Rejected in revision 12: the
  clause applies only to top-level slot/write/debug operands; nested operands
  require explicit `as text`.
- **Rounding via the shortest decimal string.** Rejected in revision 13:
  rounding a shortest-round-trip string double-rounds; `places` and
  `significant` round the exact binary value instead.
- **Runtime type applicability for lexicon values.** Rejected in revision 13:
  Lale 1.0.0 lexicons are statically homogeneous `lexicon of text to T`; there
  are no heterogeneous value types requiring runtime dispatch.
- **Uniform statement-level clauses for `warn`/`alert`/`log`.** Rejected: those
  statements take message expressions, not formatted values; formatting
  belongs in their template slots or an explicit `as text` expression.
- **Allowing `limit` on every optional.** Rejected in revision 13: optional
  applicability is static from the payload type; accepting a modifier that is
  meaningful only for the absent representation would make validity depend on
  runtime presence.

## Out of scope

- Units in formatted output.
- A full custom rendering protocol for composite types, enums, and containers
  beyond applying modifiers to embedded values and quoting binary values.
- A valid-JSON or stable serialization/round-trip format for composite output.
- Translation catalogues and message ordering.
- Run-time-selected format kinds.
- Arbitrary fill characters.
- A `general` format kind.
- Prefix printing for hexadecimal, octal, and binary output; the user can add
  a prefix by text concatenation if desired (byte and binary default output are
  explicitly unprefixed).

## Open points

None. All points O1–O14 were resolved through revision 21.

## Resolved decisions

| Id  | Decision                                                                                                                                                                                                                                                                                                        |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| O1  | Reject `significant` on integer values.                                                                                                                                                                                                                                                                         |
| O2  | Emit no prefixes; users add a prefix by text concatenation.                                                                                                                                                                                                                                                     |
| O3  | `NaN`/`Infinity` render as words; with `width` they are text right-aligned by default, with explicit alignment, spaces only, and `sign`/`padding zeros` ignored; `group` is a no-op.                                                                                                                            |
| O4  | Width and limit count code points, not terminal display width; CJK/combining-mark mismatch is accepted.                                                                                                                                                                                                         |
| O5  | No type-provided conversion; composite/enum `as text` follows the `write` default, including the `{"TypeName": {...}}` wrapper.                                                                                                                                                                                 |
| O6  | `binary` allows minimum `width`; `limit` is maximum; default alignment right; padding spaces only.                                                                                                                                                                                                              |
| O7  | `center` puts the remainder on the left (`left = ceil`, `right = floor`).                                                                                                                                                                                                                                       |
| O8  | Grouping after rounding; binary bytes left-to-right, numeric integer part right-to-left, fractional left-to-right, no exponent grouping, scientific mantissa fraction only; integer format kinds group digits; `byte`/`text` reject `group`; separators count toward width; zero padding is outside the groups. |
| O9  | Literals accept lower/mixed case; output is always uppercase.                                                                                                                                                                                                                                                   |
| O10 | Empty binary prints no characters; `limit 0` prints empty for empty content and `...` for non-empty content.                                                                                                                                                                                                    |
| O11 | `summary` placeholder is unquoted inside composites.                                                                                                                                                                                                                                                            |
| O12 | Composite modifier operands are evaluated once per clause.                                                                                                                                                                                                                                                      |
| O13 | `binary as text` exists and matches the `write`/`debug` default representation, unquoted.                                                                                                                                                                                                                       |
| O14 | `warn`/`alert`/`log` allow formatting in template slots only; they take no statement-level format clause.                                                                                                                                                                                                       |

## Revision history

| Revision | Date       | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| -------- | ---------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1        | 2026-12-28 | Initial proposal.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 2        | 2026-12-28 | Formatting defined as one type-checked operation; precedence chain; slot as text context; run-time parameter checks; default float representation; `general` deferred; format kinds as full words; `sign` two values; nested slots and chained clauses forbidden.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 3        | 2026-12-29 | Review against the codebase integrated. `as text` stated as new and defined. Clause keyword changed from `with` to `format`, removing the collision with loop and fill syntax. `format` contextual with identifier guard. Lexicon rationale replaced by "no method-call syntax". Brace escaping corrected: `\{` and `\}`, unescaped `}` stays valid. Modifier operands bounded. `sig` (later `significant`) added. Type/modifier matrix and default alignment added. Unicode width defined as code points. Units rule added. Numeric representation details fixed. Duplicate and conflicting modifier rules. Typed literal example. Metadata aligned with LDP-0012/0013. Implementation boundary, consequences, acceptance criteria, and open points added. |
| 4        | 2026-12-29 | Option A binary/byte output: default binary hex with no prefix/brackets and quoted in composites; default T-059 placeholder retained via `summary`; byte output loses `0x`. Added `summary`, `limit` (bytes/code points + `...`), `group` (bytes/digits), and `center`. Statement-level format clauses on `write`/`debug`; composite modifiers apply per embedded value with bookkeeping and compile error when none applies. Updated type matrix, compile checks, consequences, acceptance criteria, alternatives, and added open points O6–O14.                                                                                                                                                                                                           |
| 5        | 2026-12-29 | Renamed the `pad` modifier to `padding` throughout (examples, table, grammar, checks, matrix, and open points).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 6        | 2026-12-29 | Expressed the Precedence and Grammar rules in pest syntax matching `src/grammar/lale.pest` (flat `expression` rule, Pratt parser note, `postfix_core`/`postfix`, `embedded_value`, output statements).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 7        | 2026-12-29 | Renamed the `sig` modifier to `significant` throughout (examples, modifier list, grammar, matrix, checks, open points, and acceptance criteria).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 8        | 2026-12-29 | Resolved O1–O4, O7, O9, O10, O13, and O14: reject `significant` on integers; no prefixes with text-concatenation rationale; `NaN`/`Infinity` width rules; Unicode width explanation; `center` remainder on the left; mixed-case literals with uppercase output; empty binary/`limit 0`; `binary as text`; formatting in `warn`/`alert`/`log` template slots. Recorded O6 rationale, expanded O8 remaining numeric-group details, and added O5/O11/O12 examples.                                                                                                                                                                                                                                                                                             |
| 9        | 2026-12-29 | Resolved O6 (binary allows minimum `width`; `limit` is maximum; default right alignment). Resolved O8 fractional grouping left-to-right, no exponent grouping, scientific mantissa fractional grouping, constant `group 0`/negative compile error. Expanded O5/O11/O12 examples and remaining O8 details.                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 10       | 2026-12-29 | Resolved O5 (removed the type-provided conversion chapter; composite/enum `as text` follows the `write` default), O8 (grouping after rounding, fractional left-to-right, integer format kinds, `byte`/`text` rejection, separators count toward width, zero padding outside groups), O11 (unquoted `summary` placeholder inside composites), and O12 (composite modifier operands evaluated once per clause). All open points are now resolved.                                                                                                                                                                                                                                                                                                             |
| 11       | 2026-12-30 | Review fixes: modifier operands are `u32` (default and required type); optional values render `nothing` for absence and present as payload, with an optional-values row in the matrix; negative zero keeps its sign in all cases (`-0.001` with `places 1` gives `-0.0`); removed negative-computed parameter rules that unsigned operands make unreachable.                                                                                                                                                                                                                                                                                                                                                                                                |
| 12       | 2026-12-30 | Full review resolution: composite examples and `as text` use the T-059 type wrapper; format kinds recurse over composites/optionals; `significant` fixed/scientific threshold and `places` semantics defined; signed negative hex uses sign-magnitude; `padding zeros` rejects `center`; clause scope restricted to top-level operands and `warn`/`alert`/`log` have slot-only formatting; `summary` layout and per-operation scope defined; modifier domains, pointer/reference/optional rules, bookkeeping per modifier value, evaluation order, grammar notes, resolved-decisions table, and editorial fixes applied.                                                                                                                                    |
| 13       | 2026-12-30 | Review round 2: normative exact-binary rounding contract (half-even, no double rounding, carry propagation, subnormals, notation chosen after rounding, zero under `significant`); locale independence; minimum signed-integer safe magnitude; pointer representation details and backend-parity exemption; pointer-vs-hex example; static optional applicability (`limit` only for text/binary payloads); lexicon static value-type applicability clarified; JSON-shaped-not-JSON and serialization disclaimers; resource-limit/no-silent-precision-reduction rule; grammar-vs-semantic permission paragraph; staged implementation note; expanded acceptance tests.                                                                                       |
| 14       | 2026-12-30 | Final targeted clarifications: added the normative eight-step exact-decimal rounding/rendering sequence with exact decimal exponent and power-of-ten boundary rule; absent optional `binary` explicitly limited as text (code points); combined optional/composite `limit` acceptance test; pointer-address parity exemption recorded as a required T-002 acceptance qualification; resource-limit rule and tests extended to grouping, binary/composite output, and `summary` bookkeeping.                                                                                                                                                                                                                                                                 |
| 15       | 2026-12-30 | Review round 3: clarified that calls are `primary`/`fn_call` and signed literals are `primary`/`n_literal` (`limit next_limit()` and `width -1` are valid syntax); added typed-literal parentheses note; byte fields quoted in composites; explicit `scientific` zero rules for `places`/`significant`; defined constant operands for `group 0`/`significant 0`; added `sign space` padding example; defined top-level vs standalone `summary` counters; documented optional alignment jitter; recorded pointer-address/ASLR caveat; added enum `as text` example; added `warn`/`alert`/`log` alternative rationale; quoted float threshold; fixed dynamic-test code span and grammar file list; expanded acceptance tests.                                 |
| 16       | 2026-12-30 | Review round 4: distinguished direct `primary` calls from `member_access` calls in Precedence; added `group (4 - 4)` compile-error and `group (a - a)` run-time acceptance tests; qualified JSON-shaped disclaimers for enum `VariantName(...)` forms and documented enum field rendering, quoting, single-field parentheses, and zero-argument bare names; added `scientific`-alone zero (`0e+00`); removed the redundant `group` negative-literal parenthetical; specified the diagnostic hint text.                                                                                                                                                                                                                                                      |
| 17       | 2026-12-30 | Revision 17: recorded `as text` cross-references (LDP-0003, type validator, T-002) and the 1.0.0 single-threaded `summary` scope; fixed Precedence modifier-operand examples to include `format`; added per-statement formatting atomicity; adopted the precise ASLR wording and recorded pointer-address exposure as an accepted risk; added observable-output migration and precedence-diagnostic technical-debt notes; clarified the combined optional/composite `limit` test; added deep-nesting dedup and enum-rendering acceptance tests.                                                                                                                                                                                                             |
| 18       | 2026-12-30 | Debug-only pointer rendering: raw `pointer` is no longer convertible with `as text` or renderable by `write`/slots; only `debug` prints the address (and `--release` drops `debug`). Added the `debug p` diagnostic hint, updated the matrix, compile-time checks, statements, consequences, and acceptance tests, and noted debug logs remain potentially sensitive.                                                                                                                                                                                                                                                                                                                                                                                       |
| 19       | 2026-12-30 | Editorial: removed the stale "pointers" entry from the `as text` supported-type list and stated there that a raw `pointer` is not convertible; its address is debug-only.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 20       | 2026-12-30 | Rev 20: clarified that `debug` accepts a raw `pointer` in addition to `write`'s type rules; specified that optional-of-pointer, reference-to-pointer, and composite-with-pointer-field are `write`/`as text`/slot compile errors but debug-renderable; tied the pointer parity exemption to `debug` output; reworded the single-threaded note around the `summary` counter; noted enum variant names are free; expanded pointer acceptance tests.                                                                                                                                                                                                                                                                                                           |
| 21       | 2026-12-30 | Rev 21: added formatting-atomicity acceptance tests; broadened the `debug` pointer exception to pointer-bearing values consistently across sections and defined debug pointer representation in composites/optionals/references; reworded the concurrency note in terms of formatting operations; clarified that composite `width`/`limit` apply before quotation marks; expanded composite and pointer tests.                                                                                                                                                                                                                                                                                                                                              |
