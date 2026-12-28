# Lale IR Format Specification

**Status:** Authoritative reference for the line-oriented IR serialization format
**IR format version:** 2.0
**Snapshot:** Lale v0.3.1

This document is the single source of truth for the Lale Intermediate
Representation (IR) text format. It is produced by `src/ir/printer.rs` and
consumed by `src/ir/parser.rs`. The interpreter and future AOT backends consume
this format.

> **Terminology:** Terms in this specification follow the [Lale Terminology](terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the value-level terms used here — variable, binding, storage slot, descriptor, reference, origin, copy, and move — read it. The terminology guide is non-normative for language rules and may lag behind this specification.

The IR itself is a **block-based control-flow graph (CFG)** with single-assignment
(SSA) values. It is not a structured tree and contains no `phi` or `Select` nodes:
mutable and cross-branch values flow through memory (`alloca`/`load`/`store`)
instead of `phi` nodes.

---

## 1. Overview

A serialized module is a plain-text, line-oriented file. Each construct occupies
one line, except function bodies, which span multiple lines delimited by braces.

```text
; ir-version: 2.0
; Module: example

%text = type { ptr: ptr, bytes: u64, chars: u64 }

declare @write(i32, ptr<i8>, i64) -> i64
declare @lib_ints(u64) -> ptr [copy array 1 0]

@answer: i64 = 42

export func @main(%0 n: i64) -> i64 {
entry:
    %1 = alloca i64
    store %0, %1, i64
    %2 = load i64 %1
    %3 = const i64 0
    %4 = gt %2, %3
    condbr %4, %then, %else
then:
    %5 = const i64 1
    br %merge
else:
    %6 = const i64 2
    br %merge
merge:
    %7 = add %5, %6
    ret %7
}
```

---

## 2. Versioning

Every serialized module begins with a version line:

```text
; ir-version: <major>.<minor>
```

- **major** — increments on breaking changes. A parser MUST reject an unsupported
  major version.
- **minor** — increments on additive, backward-compatible changes. A parser may
  accept any minor version within a supported major version.

The current major/minor are defined in `src/ir/mod.rs` as `IR_FORMAT_MAJOR` and
`IR_FORMAT_MINOR`. Major 2.0 removes the `vec<T>` type spelling and the
`buildvec*` / `extractvecelem` instructions (LDP-0003 Phase 6e), so a 1.x reader
cannot consume a 2.x module and vice versa. Minor 1.1 added the optional
`ffi_contract` suffix on an extern declaration (§4).

---

## 3. Lexical grammar

- The file is a sequence of lines separated by `\n` (a trailing `\r` is ignored).
- A line comment begins with `;` and runs to the end of the line.
- Whitespace separates tokens; indentation is not significant.
- Blank lines are ignored.

### Tokens

- **ident** — a run of non-whitespace characters other than the punctuation
  below, `;`, and `"`.
- **string** — `"..."` with Rust `escape_default` escapes: `\n`, `\t`, `\r`,
  `\\`, `\"`, and `\u{...}`.
- **punct** — one of `= : , ( ) { } [ ] < >`.
- **arrow** — `->` is lexed as a single token.

SSA values are written `%N` (an `ident`). Block references are written
`%block-name`. Function/global/extern names are written `@name`. Struct names are
written `%name`.

---

## 4. Module grammar

```text
module         := version_line module_header struct_section? extern_section?
                  global_section? function*
version_line   := "; ir-version: " major "." minor
module_header  := "; Module: " name

struct_section := ("; Struct definitions" line)? struct_def*
struct_def     := "%" name " = type { " field (", " field)* " }"
field          := name ": " type

extern_section := ("; External functions" line)? extern_def*
extern_def     := "declare @" name "(" params ")" "->" type
                  (" [" ffi_contract "]")?
params         := (type (", " type)* (", ...")?)?

ffi_contract   := mode ("array " rank (" " index)* | "text " index | "binary " index)
mode           := "ref" | "readonly ref" | "copy"
index          := digit+          ; 0-based parameter index binding an extent

global_section := ("; Global variables" line)? global_def*
global_def     := linkage? "@" name ":" type (" = " constant)?
                 (" ; unit: <" unit ">")?

function       := linkage? "func @" name "(" params_defs ")" "->" type unit_opt?
                 "{" block* "}"
params_defs    := (param (", " param)*)?
param          := value_id name ":" type unit_opt?
unit_opt       := "<" unit ">"

block          := name ":" instruction*
```

`linkage` is one of `export`, `import`, or absent (internal).

The optional `ffi_contract` on an extern declaration records how a foreign
function's returned pointer becomes a Lale descriptor (LDP-0003 §3.3.2). It is
absent for every scalar-returning extern. The `index` values are 0-based
positions in `params` whose runtime values provide the result's extents.

---

## 5. Types

`type` matches the `IrType` `Display` form:

| Form                          | Meaning                        |
| ----------------------------- | ------------------------------ |
| `void`                        | `Void`                         |
| `bool`                        | `Bool`                         |
| `i8` `i16` `i32` `i64`        | signed integers                |
| `u8` `u16` `u32` `u64`        | unsigned integers              |
| `f16` `f32` `f64`             | IEEE-754 floats                |
| `char`                        | Unicode scalar                 |
| `ptr`                         | opaque pointer (`Ptr(Void)`)   |
| `ptr<T>`                      | typed pointer                  |
| `array<T>`                    | dynamic array, rank 1          |
| `2D array<T>` … `ND array<T>` | dynamic array, rank N          |
| `[N x T]`                     | inline fixed array (field)     |
| `lexicon<K, V>`               | lexicon descriptor             |
| `%Name`                       | struct reference               |
| `T?`                          | optional                       |
| `ref<T>`                      | non-owning reference value     |
| `fn<T1, T2> returns R`        | typed function pointer (T-023) |

`array<T>` carries the element type and the rank only. Extents are values, not
part of the type: `array of i32 of 5 elements` and `array of i32` are the same
IR type (LDP-0003 §2.1.1, §2.1.10). `[N x T]` survives for an `inline` field,
which has compile-time extents and no descriptor.

`ref<T>` is a non-owning reference value and is always **8 bytes**, 8-byte
aligned. The target type determines what the pointer designates (LDP-0013
§3.1.4): for count-carrying targets (`array<T>`, `text`, `binary`) it points at
a materialised copy of the target's descriptor, whose payload bytes stay shared
with the origin; for storage targets (scalars, `ptr<T>`, structs, enums,
optionals, lexicons) it points at the origin's storage slot. `readonly` is a
compile-time capability only: it has no runtime bit and no separate IR type,
so writable and read-only references share `ref<T>` and are distinguished before
IR generation. The reference representation adds no IR syntax or serialisation
change. `lexicon<K, V>` is the 56-byte insertion-ordered lexicon descriptor of
LDP-0005 §3.7 on the 64-bit hosts 1.0.0 supports.

Nested pointer and array types use nested angle brackets, e.g.
`ptr<ptr<i32>>`, `2D array<f64>`.

`fn<T1, T2> returns R` is a typed **code** pointer (T-023): one 8-byte word,
8-byte aligned, distinct from `ptr<T>`. It is not dereferenceable through
`value at`. The parameter and return types are part of the type identity and
carry the call contract for `callindirect`; units are source-level information
and are not part of the IR type.

---

## 6. Constants

`constant` (used only in global initializers):

| Form                         | Meaning                                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------- |
| `N`                          | signed integer (`Constant::Int`)                                                      |
| `Nu`                         | unsigned integer (`Constant::Uint`)                                                   |
| `N.N` / `Ne±N`               | float (`Constant::Float`)                                                             |
| `true` / `false`             | boolean (`Constant::Bool`)                                                            |
| `"..."`                      | string (`Constant::String`)                                                           |
| `null`                       | null pointer (`Constant::Null`)                                                       |
| `zeroinit`                   | zero-initialized (`Constant::Zero`)                                                   |
| `[ c, c, ... ]`              | array (`Constant::Array`)                                                             |
| `{ name: c, ... }`           | struct literal (`Constant::Struct`)                                                   |
| `variant T { name: c, ... }` | enum value (`Constant::Variant`); `T` is the variant struct type, e.g. `Thing__Named` |

---

## 7. Instructions

Every value-producing instruction has the form `%dst = op operands`. Effect
instructions have no destination. Terminators end a block.

### Arithmetic, bitwise

| Opcode                                                  | Form                                       |
| ------------------------------------------------------- | ------------------------------------------ |
| `add` `sub` `mul` `div` `rem`                           | `%d = op %l, %r`                           |
| `neg`                                                   | `%d = neg %s`                              |
| `ptrdiff`                                               | `%d = ptrdiff %l, %r`                      |
| `pow`                                                   | `%d = pow %base, %exp`                     |
| `dot`                                                   | `%d = dot %l, %r` (scalar product)         |
| `determinant`                                           | `%d = determinant %descriptor, T`          |
| `inverse`                                               | `%d = inverse %descriptor, T`              |
| `checked_add` `checked_sub` `checked_mul` `checked_pow` | `%d = op T %l, %r at "file" line col`      |
| `checked_neg`                                           | `%d = checked_neg T %s at "file" line col` |
| `abs`                                                   | `%d = abs T %s at "file" line col`         |
| `bitand` `bitor` `bitxor`                               | `%d = op %l, %r`                           |
| `bitnot`                                                | `%d = bitnot %s`                           |
| `shl` `shr` `ushr`                                      | `%d = op %l, %r`                           |

`determinant` and `inverse` take the **address** of a rank-2 descriptor and its
element type. `determinant` yields a scalar; `inverse` yields the optional form
of the rank-2 array (absent when a pivot is exactly zero). The elimination is the
canonical partial-pivoting LU of LDP-0003 §3.7, so the instruction _is_ the
contract every backend must reproduce (ARCHITECTURE.md §4.7.10).

### Comparison & logical

| Opcode                        | Form             |
| ----------------------------- | ---------------- |
| `eq` `ne` `lt` `le` `gt` `ge` | `%d = op %l, %r` |
| `and` `or` `xor`              | `%d = op %l, %r` |
| `not`                         | `%d = not %s`    |

### Memory

| Opcode        | Form                                               |
| ------------- | -------------------------------------------------- |
| `alloca`      | `%d = alloca T`                                    |
| `load`        | `%d = load T %ptr`                                 |
| `store`       | `store %val, %ptr, T`                              |
| `gep`         | `%d = gep %base, %i1, ...`                         |
| `getfieldptr` | `%d = getfieldptr %Struct %base, N`                |
| `fieldptr`    | `%d = fieldptr %Struct %base, field`               |
| `ptrtoint`    | `%d = ptrtoint %s`                                 |
| `inttoptr`    | `%d = inttoptr %s`                                 |
| `boundscheck` | `boundscheck %idx, %len, "msg", "file", line, col` |
| `zerocheck`   | `zerocheck %v, "msg", "file", line, col`           |

### Constants

| Opcode             | Form                         |
| ------------------ | ---------------------------- |
| `const` (int)      | `%d = const T N`             |
| `const` (uint)     | `%d = const T Nu`            |
| `const` (float)    | `%d = const T N.N`           |
| `const` (bool)     | `%d = const bool true/false` |
| `const` (string)   | `%d = const text "..."`      |
| `const` (null)     | `%d = const ptr null`        |
| `const` (null int) | `%d = const ptr 0`           |

### Control flow

| Opcode       | Form                         |
| ------------ | ---------------------------- |
| `br`         | `br %block`                  |
| `condbr`     | `condbr %cond, %then, %else` |
| `ret`        | `ret %val`                   |
| `ret` (void) | `ret void`                   |

### Calls

| Opcode         | Form                                                   |
| -------------- | ------------------------------------------------------ |
| `call`         | `%d = call @func(%a, ...) [at "file" line col]`        |
| `call` (void)  | `call @func(%a, ...) [at "file" line col]`             |
| `fnaddr`       | `%d = fnaddr @func`                                    |
| `callindirect` | `%d = callindirect %ptr(%a, ...) [at "file" line col]` |

`@func` resolves to an internal function if the module defines it, otherwise to
an external function. `fnaddr` materialises a function address as a value of
`fn<...> returns ...` type; `callindirect` invokes the function whose address is
held in `%ptr`, whose type supplies the parameter and return types.

### Type conversions

| Opcode                                                          | Form              |
| --------------------------------------------------------------- | ----------------- |
| `trunc` `sext` `zext`                                           | `%d = op %s to T` |
| `fptosi` `fptoui` `sitofp` `uitofp` `fptrunc` `fpext` `bitcast` | `%d = op %s to T` |

### Structs, optionals, strings, error stack, tests

| Opcode           | Form                                                       |
| ---------------- | ---------------------------------------------------------- |
| `buildstruct`    | `%d = buildstruct %Struct { %f1, ... }`                    |
| `extractfield`   | `%d = extractfield %Struct %s, N`                          |
| `insertfield`    | `%d = insertfield %Struct %s, N, %v`                       |
| `concat`         | `%d = concat %l, %r`                                       |
| `textcopy`       | `%d = textcopy %s`                                         |
| `some`           | `%d = some %v`                                             |
| `none`           | `%d = none`                                                |
| `unwrapoptional` | `%d = unwrapoptional %Struct %s, "msg" at "file" line col` |
| `pusherror`      | `pusherror %v`                                             |
| `poperror`       | `%d = poperror`                                            |
| `errorcount`     | `%d = errorcount`                                          |
| `drainerrors`    | `drainerrors stdout\|stderr [prefix "p"] [ts]`             |
| `assertunit`     | `assertunit %v, <unit>`                                    |
| `testbegin`      | `testbegin "suite" "case"`                                 |
| `testfail`       | `testfail "file" line col`                                 |
| `testend`        | `testend`                                                  |
| `globaladdr`     | `%d = globaladdr @name`                                    |

---

## 8. Semantics and determinism

- **SSA** — each `%N` is defined exactly once within its function.
- **Block CFG** — every block ends in exactly one terminator (`br`, `condbr`,
  `ret`, or `ret void`). There are no `phi` or `Select` nodes; values that must
  live across a merge are written to and loaded from allocas.
- **No undefined behaviour** — every value is a concrete result. Integer overflow
  traps by default via `checked_*` instructions; `--unchecked-overflow` emits the
  wrapping `add`/`sub`/`mul`/`neg` forms. Division/remainder by zero trap via
  `zerocheck`. Floating-point follows IEEE-754 (Rust `f32`/`f64` semantics).
- **Backend independence** — the interpreter is the golden reference. A backend is
  correct iff its observable output `(stdout, stderr, exit_code)` matches the
  interpreter for every valid module.

---

## 9. Known limitations

- Global physical units are currently emitted as a trailing `; unit: <...>`
  comment and are not reconstructed by the parser. Parameter and return units are
  machine-readable inline tokens.
- A binary serialization counterpart may be added later for performance; it is
  not part of this version.
