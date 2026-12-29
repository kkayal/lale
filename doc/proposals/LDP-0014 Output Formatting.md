---
number: LDP-0014
title: Output Formatting
scope: language
milestone: 1.0.0
status: proposed
revision: 3
author: (maintainer)
created: 2026-12-29
decided:
implemented:
docs-touched: doc/lale.md, doc/terminology.md, doc/TODO.md
---

# LDP-0014: Output Formatting

## Summary

Lale's output formatting is part of the language, not a text value interpreted
at run time. Formatting is a postfix clause introduced by `format`, applied to
a value and producing `text`. It may be used inside a text-literal slot and in
any expression position. Format kind, modifier set, and value type are checked
by the compiler; the values of computed width, place, and significant-digit
parameters are checked at run time.

This proposal also introduces the `as text` conversion. It does not exist in
the current codebase; the type conversion validator rejects numeric-to-text
conversions. Defining that conversion is a prerequisite of this proposal and
is part of its scope.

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
  a *value* in a slot; it can never be the specification.

Rust and Python offer type-aware formatting with `{}` placeholders, but their
format specifications are still text parsed at compile time (Rust) or run
time (Python). C offers neither type checking nor any protection against
externally supplied formats. Lale closes both gaps.

Units are deliberately not handled by formatting. A user who wants a unit in
the output writes `#unit of` explicitly.

## Design

### Two forms, one definition

Formatting appears in two places, with identical semantics:

```lale
write "Age: {age format pad spaces, width 6}"
var foo as text = age as text format pad spaces, width 6
```

A slot in a text literal is a text-producing expression. The expression form
is the general case; the slot is not a separate formatting mechanism. The
result of `age as text format ...` is an ordinary `text` value and can be
stored, concatenated, passed to a function, or placed in a lexicon.

No method-style form such as `age.format(...)` is introduced: Lale has no
method-call syntax. (Dot syntax exists for struct fields, `.elements`,
`.bytes`, and module-qualified paths, not for value operations.)

### One operation, not a conversion followed by modifiers

`v as text format ...` is a single operation: formatting. It is type-checked
against the type of `v`, and its result is `text`. There is no intermediate
text value that the modifiers would then operate on. That is why numeric
modifiers are legal here at all: `places`, `sign`, and the format kinds are
checked against the type of `v`, not against a pre-existing text value.

The implicit text conversion applies to a *plain* slot expression only:

```lale
write "Count: {n + 1}"                  // n + 1 is converted at slot top level
write "Age: {age format width 6}"       // conversion is part of the format clause
```

### The `as text` conversion (new)

`as text` converts a value to `text`. It is defined by this proposal.

- Supported for integer and floating-point types, `text` (no-op), `bool`,
  `char`, `byte`, pointers, references, and optional values (`none` renders as
  `none`).
- For integers and floats it produces the default representation described
  below.
- Units are not emitted; a unit-bearing numeric value converts to its numeric
  part.
- The result is a new `text` value owned by the receiver, following the
  ownership and temporary rules of LDP-0003.
- Struct and enum values, containers, and `binary` are **not** covered by
  `as text` in this proposal. Their rendering stays whatever the compiler
  already produces for output; it is not a type-provided conversion, and no
  format clause may be attached to them.

### Format clause

A format clause is `format` followed by one or more comma-separated
modifiers. It is a postfix construct of the expression grammar.

```lale
write "Hello {name}!"
write "Ratio: {ratio format pad zeros, width 10, places 3}"
write "Hex: {flags format hexadecimal, pad zeros, width 8}"
write "Value: {big format scientific, sig 6}"
```

Where the clause is allowed:

- After `as text` in any expression position:
  `age as text format width 6`.
- Directly on a value inside a slot, where it implies `as text`:
  `{age format width 6}` is `{age as text format width 6}`.
- Nowhere else. `age format width 6` outside a slot, and
  `age as i64 format width 6`, are compiler errors.

The keyword `format` is contextual. It is recognised as a clause only in the
positions above, with an `!identifier_continue` guard, so a variable named
`format` remains usable. It does not collide with `with` in
`loop over lex with key and val` or in array fill (`... filled with expr`),
which keeps its own contextual rules unchanged.

An empty modifier list is a parse error. A second `format` clause on the same
operand, including through parentheses, is a compiler error.

### Precedence

The clause is the last postfix step, after `as`:

```text
primary        ::= literal | identifier | "(" expression ")"
postfix        ::= primary { "as" type-name } [ format-clause ]
multiplicative ::= postfix { ("*" | "/") postfix }
additive       ::= multiplicative { ("+" | "-") multiplicative }
concat         ::= additive { "~" additive }
```

The existing postfix operations (`x.field`, `xs[i]`, calls, `?`,
`has value`/`has no value`, `unsafe bitcast`, multiple `as`) all bind tighter
than or equal to `as` and therefore tighter than the format clause. The clause
applies to the whole postfix chain to its left.

Because the clause takes bounded operands (below), it does not swallow the
rest of the expression:

```lale
write "{a + b format width 6}"        // a + (b format width 6): error, number + text
write "{(a with...) }"                // see note
write "{(a as text format width 6) ~ b}"   // allowed when b is text
write "{(a + b) as text format width 6}"   // allowed when a and b are numbers
```

Formatting a compound arithmetic expression requires parentheses around it.
Formatting may then be used as an operand of `~` or another operator if the
resulting types match.

### Modifier operands

`width`, `places`, and `sig` take a *bounded* expression: a literal, an
identifier, a call, or a parenthesised expression. They do not take a trailing
arithmetic expression.

```lale
var age_text as text = age as text format width w       // allowed
write "Ratio: {ratio format width (w + 2), places p}"   // allowed
write "{age as text format width 6 ~ \"!\"}"            // width 6 applies, then ~ concat
```

The value expression is evaluated once. Evaluation order is left to right
through the modifier list, and side effects inside a modifier expression occur
in that order before output is produced.

The operand type must be an integer type and must be unitless. `byte` is not
accepted. A constant operand that is negative is a compile error; a computed
negative value is a run-time error.

### Modifier list

Modifiers are comma-separated key-value pairs or standalone format kinds, in
any order. Each modifier may occur at most once; additionally, at most one
format kind, at most one alignment, at most one `pad`, at most one `sign`, and
at most one of `places` and `sig` may appear.

| Modifier | Value | Meaning |
| --- | --- | --- |
| `width` | integer expression | Minimum field width; never truncates |
| `places` | integer expression | Digits after the decimal point |
| `sig` | integer expression | Significant digits in total |
| `pad` | `zeros` or `spaces` | Fill character; default `spaces` |
| `sign` | `plus` or `space` | `plus`: force `+` for non-negative; `space`: leading space instead |
| `decimal` | — | Fixed-point decimal |
| `hexadecimal` | — | Hexadecimal |
| `octal` | — | Octal |
| `binary` | — | Binary |
| `scientific` | — | Scientific notation |
| `left` | — | Left alignment |
| `right` | — | Right alignment |

`places` fixes digits after the decimal point; `sig` fixes the total number of
significant digits and lets the representation choose fixed or scientific
notation. The two are mutually exclusive.

### Numeric representation

Integer values without a format kind are printed in decimal. Floating-point
values without a format kind follow the existing shortest-round-trip rule
documented in `doc/lale.md` ("Float Formatting"): shortest representation that
converts back to the same value, fixed notation for magnitudes in the
existing compact range, scientific notation outside it, `.0` stripped where
the existing rule strips it.

Details fixed by this proposal:

- Rounding for `places` and `sig` is round-half-to-even.
- A value that rounds to zero keeps the sign of the original value unless
  the result is exactly zero from an exact zero input; `-0.0` and a rounded
  negative zero both render without a sign in the default representation.
- `NaN`, `Infinity`, and `-Infinity` are rendered as those words in every
  mode; `places`, `sig`, `sign`, and `pad zeros` do not alter them.
- `scientific` writes a mantissa with one digit before the point, `e`, an
  explicit exponent sign, and at least two exponent digits (`1.23e+05`).
- `decimal` without `places` and without `sig` uses the shortest-round-trip
  digits in fixed notation, and does not use scientific notation.
- `scientific` without `places` and without `sig` uses the shortest-round-trip
  digits in scientific notation.
- `hexadecimal`, `octal`, and `binary` are unsigned representations of the
  integer's bits, written with a leading `-` for negative signed values
  (sign-magnitude; not two's complement) and with lowercase digits and no
  prefix unless a prefix form is requested. Prefixes, if wanted, are the
  subject of a later decision; the default has none.
- Alignment: numbers right, text left. `left` and `right` only override
  these defaults.

### Width, padding, and signs

`width` is a minimum width; values are never truncated. A negative numeric
value always prints its `-` sign. The sign counts towards the width, and zero
padding is placed after the sign:

```lale
write "{value as text format sign plus, width 4, pad zeros}"   // -42 -> "-042", 42 -> "+042"
```

`pad zeros` is valid only for numeric types with right alignment. With
`scientific`, the sign is the leading character of the field and zero padding
fills between the sign and the mantissa. Any other combination of `pad zeros`
with a non-numeric value or with left alignment is a compiler error.

`pad spaces` is valid for all formattable types.

### Width of text values (Unicode)

For `text` values, `width` counts **code points** (the unit of `.chars`), not
bytes and not terminal display cells. Padding is inserted as spaces, or as
`zeros` where permitted. Lale does not model display width; a table aligned by
code points may not look aligned with combining marks or double-width
characters, and that is accepted.

### Type and modifier matrix

| Category | `width`/`left`/`right` | `sign` | `pad zeros` | `places`/`sig` | format kinds |
| --- | --- | --- | --- | --- | --- |
| signed integers | yes | yes | yes | no | decimal, hexadecimal, octal, binary |
| unsigned integers | yes | no | yes | no | decimal, hexadecimal, octal, binary |
| floats | yes | yes | yes | yes | decimal, scientific |
| `bool` | yes | no | no | no | no |
| `char` | yes | no | no | no | no |
| `byte` | yes | no | no | no | no |
| `text` | yes | no | no | no | no |
| pointers, references | yes | no | no | no | no |
| structs, enums, containers, `binary` | no format clause | — | — | — | — |

Default alignment: integers, floats, `byte`, and pointers right; `text`,
`bool`, and `char` left.

`bool` renders as `true`/`false`; `char` as the character itself; `byte` by the
compiler's existing byte representation.

### Units

A numeric value that carries a unit may be formatted; the unit is not emitted.
`width`, `places`, and `sig` must be unitless, and a unit-bearing operand is a
compile error in those positions. `#unit of` is the only way to print a unit.

### Run-time values of width, places, and sig

Types are compile-checked; values are not. A negative computed `width`,
`places`, or `sig` is a run-time error, not a silent clamp to zero. A computed
`width` is not capped; a value large enough to exhaust memory is a run-time
error during output, reported through the normal error mechanism, not a
compile-time diagnostic.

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
defined by Lale and is not part of this proposal.

## Grammar

```text
slot          ::= "{" expression "}"
format-clause ::= "format" modifier { "," modifier }
modifier      ::= "width" bounded-expression
                | "places" bounded-expression
                | "sig" bounded-expression
                | "pad" ( "zeros" | "spaces" )
                | "sign" ( "plus" | "space" )
                | "left"
                | "right"
                | format-kind
format-kind   ::= "decimal" | "hexadecimal" | "octal" | "binary" | "scientific"
bounded-expression ::= literal | identifier | call | "(" expression ")"
```

The precedence chain is given under **Precedence**.

`format`, the modifier names, and the format kinds are contextual words, not
reserved keywords. They are recognised only in modifier position, guarded
against being the prefix of a longer identifier (`!identifier_continue`), in
the style already used for `filled` and `element`. `binary` is also a built-in
type name and `left`, `right`, `width` are valid identifiers elsewhere; none
of them is affected.

The collision that existed in revision 2 — `with` serving both as the format
clause keyword and as the filler of `loop over ... with key and val` and
`filled with expr` — is removed by renaming the clause keyword to `format`.
Those constructs are unchanged.

## Compile-time checks

- Format clause in an unsupported position (outside `as text`, outside a
  slot, or after `as` to a type other than `text`).
- Empty modifier list; second clause on the same operand.
- Duplicate modifier; more than one format kind, alignment, `pad`, `sign`;
  both `places` and `sig`.
- Format kind or modifier that does not apply to the value's type, per the
  matrix.
- `pad zeros` with a text-like value or with left alignment.
- `places` or `sig` on a non-floating-point value.
- `sign` on an unsigned, text-like, or unit-bearing value.
- Format kind on a type that has none.
- Non-integer or unit-bearing operand to `width`, `places`, `sig`.
- Constant negative operand to `width`, `places`, `sig`.
- A format clause on a struct, enum, container, or `binary` value.
- Nested slots.

## Diagnostics

`{a + b format width 6}` parses as `a + (b format width 6)` and reports a
type error at `a + ...`, which is not where the author looked. The diagnostic
should point at the operand that was converted and suggest parenthesising the
subexpression. This is the one position where precedence is visible to the
author.

## Implementation boundary

- The conversion and the clause are lowered to a runtime helper pair, in the
  style of the existing `__lale_*_to_str_*` hooks: one entry per value
  category, taking the value, the format kind, and the computed parameters,
  and returning a newly allocated `text`. The exact ABI names belong to the
  ABI appendix.
- The interpreter and any future AOT backend must produce byte-identical
  output for every combination in the matrix. The numeric rules above are the
  parity contract; the default float representation is the existing one in
  `doc/lale.md`.
- Runtime errors (negative parameters, allocation failure during output)
  surface through the normal error mechanism, with the error stack of the
  program, not as a panic in the runtime.
- The AST/parser work touches `lale.pest` (`character`, `string_text`,
  `triple_text`, `postfix_core`) and the Pratt parser in
  `src/ast/expr_parser.rs`, plus `expand_escapes`.
- The semantic work adds the `as text` conversion to the type validator and
  the modifier matrix as a check of its own.

## Consequences

- `as text` becomes available to users beyond output, in any expression.
- Text literals gain one escape sequence; existing literals keep working.
- The grammar gains one contextual keyword and one postfix step.
- Existing output of primitives is unchanged when no clause is used, because
  the default representation is the current one.
- The effort estimate for T-002 grows: the conversion and the runtime helper
  must be written, not merely wired up.

## Acceptance criteria

- Grammar tests: clause after `as text`, clause in a slot, clause rejected
  outside both, second clause rejected, empty list rejected, `format` usable
  as an identifier, `loop over ... with key and val` and `filled with expr`
  unchanged.
- Precedence tests: the three examples in the Precedence section, including
  the diagnosed type error and its hint.
- Matrix tests: at least one allowed and one rejected combination per row.
- Dynamic parameter tests: negative constant rejected at compile time, negative
  computed value at run time, large width at run time.
- Numeric tests: rounding of ties, `-0.0`, `NaN`/`±Infinity`, scientific
  spelling, hex/octal/binary of negative values, `sig` versus `places`.
- Unicode width test: a string with a combining mark is padded by code points.
- Unit test: unit-bearing number formats, unit-bearing width is rejected.
- Regression test: existing default output of every primitive type is
  unchanged.
- Interpreter/AOT parity is part of the T-002 acceptance, not of this LDP's
  own test set.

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
- **Arbitrary fill character (`pad '-'`).** Deferred; the syntax is
  key-with-value, so a later extension does not change the grammar.
- **Format kind as a run-time value.** Rejected: choosing between decimal and
  hexadecimal at run time is two branches, not a type-system feature.
- **Translation catalogues containing templates.** Rejected: catalogues carry
  text only; formatting is written in code.
- **Significant digits folded into `places`.** Rejected: `places` always counts
  digits after the decimal point; `sig` is a separate modifier.

## Out of scope

- Units in formatted output.
- Container, struct, enum, and `binary` rendering.
- Translation catalogues and message ordering.
- Run-time-selected format kinds.
- Arbitrary fill characters.
- A `general` format kind.
- Prefixes for hexadecimal, octal, and binary output.

## Open points

| Id | Point | Recommendation |
| --- | --- | --- |
| O1 | `sig` on integers: allowed (informative) or rejected? | Reject; integers have an exact representation, `width` covers padding. |
| O2 | Prefixes for hexadecimal/octal/binary (`0x`, `0o`, `0b`) | Defer to a later amendment; default none for now. |
| O3 | `NaN`/`Infinity` with `width` and alignment | Pad as text, right-aligned with numbers, ignore `sign` and `pad zeros`. |
| O4 | Display width for text (double-width CJK, combining marks) | Keep code points for 1.0.0; a display-width modifier would be a separate proposal. |
| O5 | Whether `as text` for structs/enums should become a type-provided conversion via a `type` body | Separate proposal; not needed for T-002. |

## Revision history

| Revision | Date | Change |
| --- | --- | --- |
| 1 | 2026-12-28 | Initial proposal. |
| 2 | 2026-12-28 | Formatting defined as one type-checked operation; precedence chain; slot as text context; run-time parameter checks; default float representation; `general` deferred; format kinds as full words; `sign` two values; nested slots and chained clauses forbidden. |
| 3 | 2026-12-29 | Review against the codebase integrated. `as text` stated as new and defined. Clause keyword changed from `with` to `format`, removing the collision with loop and fill syntax. `format` contextual with identifier guard. Lexicon rationale replaced by "no method-call syntax". Brace escaping corrected: `\{` and `\}`, unescaped `}` stays valid. Modifier operands bounded. `sig` added. Type/modifier matrix and default alignment added. Unicode width defined as code points. Units rule added. Numeric representation details fixed. Duplicate and conflicting modifier rules. Typed literal example. Metadata aligned with LDP-0012/0013. Implementation boundary, consequences, acceptance criteria, and open points added. |
