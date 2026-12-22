---
number: LDP-0012
title: Parameter Passing, `ref` Values, and Alias Explicitness
status: accepted
scope: language
milestone: 1.0.0
author: Kağan Kayal
decided-by: Kağan Kayal
created: 2026-12-21
decided: 2026-12-23
implemented: null # accepted 2026-12-23; implementation pending further testing
supersedes: null
superseded-by: null
docs-touched:
  - AGENTS.md
  - doc/ARCHITECTURE.md
  - doc/TODO.md
  - doc/lale.md
  - doc/roadmap.md
  - doc/stdlib.md
---

# Parameter Passing, `ref` Values, and Alias Explicitness

> **Terminology:** Terms in this record follow the [Lale Terminology](../terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the terms used here — binding, storage slot, origin, reference value, alias, copy, and move — read it. The terminology guide is non-normative for language rules; this record defines the rules.

## Contents

- [1. Objective](#1-objective)
- [2. Definition](#2-definition)
- [3. Rules](#3-rules)
- [4. Implementation boundary](#4-implementation-boundary)
- [5. Alternatives considered](#5-alternatives-considered)
- [6. Consequences](#6-consequences)
- [7. Acceptance criteria](#7-acceptance-criteria)
- [8. Open points](#8-open-points)

## 1. Objective

Every significant behaviour in Lale is explicit at the point where it
matters. Aliasing through a parameter is not: `fn bump(ref xs as array of
i32)` performs caller-visible mutation, yet the caller writes `bump(xs)`
with no marker. At the same time the same keyword `ref` plays three
unrelated roles: the pass-mode modifier `ref xs as T`, the reference type
`ref of T` created by `ref to x`, and the FFI return marker `ref`. The
design discussion in LDP-0011 established that the pass-mode modifier is
the only aliasing that is not visible at the call site, and that removing
it is not a rename: `ref of T` was limited to count-carrying types, the
alias and reference-value semantics differ, `copy of T` is not a type, and removing
pass mode touches the standard library, compiler machinery, and two
existing records.

This record resolves that decision as **Option B — full unification**:

- there are no parameter pass modes;
- every parameter is passed by value, like every other binding;
- `ref of T` is the one reference type, generalised to all value types;
- the caller writes `ref to x` to pass a reference, making aliasing
  explicit;
- `copy` remains a copy-acknowledgement annotation on a parameter, not a
  pass mode; `copy of T` is not introduced as a type.

The detailed reference semantics for arrays and views are carried by the
complete restatement of LDP-0003 in **LDP-0013**, and the lexicon
rules are revised in place in **LDP-0005** revision 33. This record sets
the shared core-language rule those two records adopt.

## 2. Definition

**All parameters are by value.** A parameter always has the ordinary
binding semantics of its declared type: primitives and `pointer` copy
bitwise; an owning aggregate (`text`, `binary`, `array`, `struct`,
`enum`, `T?`, `lexicon`) deep-copies an lvalue argument and moves an
rvalue argument. There is no `ref` parameter modifier and no `ByRef`
parameter mode.

**`copy` is an annotation, not a pass mode.** The word `copy` before a
parameter (`fn total(copy xs as array of i32)`) has exactly the same
semantics as the unannotated parameter. Its only effect is to acknowledge
the by-value copy and silence the definition-site aggregate-copy warning.
It does not change the calling convention and is not part of the
parameter's type.

**`ref of T` is a reference value type.** It is written `ref of T`
(optionally `readonly ref of T`) and covers every value type: numeric
types, `bool`, `byte`, `char`, `pointer`, `text`, `binary`, arrays,
structs, enums, optionals, and lexicons. `ref of ref of T`,
`ref of view of T`, and `ref of void` are rejected. A single struct field
may hold a reference; array elements and lexicon value types continue to
exclude references transitively (§2.1.12 of LDP-0013; LDP-0005).

**Explicit creation and passing.** A reference is created with `ref to x`
from an addressable stored value. Its value is passed like any other
value. If a function declares `fn add(lex as ref of lexicon of text to
i64)`, the caller writes `add(ref to names)`; `add(names)` does not
compile because there is no implicit conversion between an owning value
and a reference.

**Access through a reference is explicit.** `value at r` reads a reference's
target and `value at r = v` writes it (subject to `readonly` and to the
target's kind). This is distinct from the raw-pointer form
`unsafe value at p`. Count-carrying references keep their target's
descriptor operations (`r[i]`, `r.elements`, `.bytes`, `.chars`) and
storage references project fields and elements through the reference; the
complete rule is in LDP-0013 §3.1.4.

**No new `copy of T` type.** `copy of x` remains the call-site expression
operator that materialises an owned copy of a reference (or an explicit
deep copy of an owning value). `copy of T` is not a type constructor, not
a parameter type, and not a type annotation; writing it in a type position
is a compile error.

**Scope boundary.** This record decides parameter passing, the role of
the `ref` keyword, the general reference coverage, and the copying
annotation. LDP-0013 carries the complete amended array/view/reference
decision (including representation, freeze, escape, and FFI details).
LDP-0005 revision 33 carries the lexicon rules that use references.

## 3. Rules

### 3.1 Parameter passing

1. Every parameter is passed by value. No syntax adds a parameter pass
   mode; there is no `ref` or `copy` pass mode in the grammar.
2. The parameter production in `lale.pest` is `fn_parameter = { (kw_copy ~
ms_ln)? ~ single_identifier ~ ms_ln ~ kw_as ~ ms_ln ~ type_name ~
(unit)? }`. A leading `copy` is an annotation only.
3. Passing an lvalue to an owning parameter deep-copies it; passing an
   rvalue moves it. Passing a `ref of T` / `readonly ref of T` parameter
   copies only the reference value (`O(1)` for a count-carrying
   descriptor; one address for a storage reference).
4. For `text`, `binary`, array, struct, enum, optional, and lexicon
   parameters the compiler warns once at the function definition when the
   parameter may be copied by value at every call. `copy` before the
   parameter silences that warning; an unannotated parameter keeps it.
5. The aggregate-copy warning remains definition-site. A caller-side
   `copy of x` cannot silence a definition-site warning; the callee's
   `copy` annotation is the suppression mechanism.

### 3.2 Reference values at call sites

1. A parameter declared `xs as ref of T` or `xs as readonly ref of T` is a
   by-value parameter whose type is a reference. An owning value is not
   implicitly converted to a reference, so the caller passes `ref to x`.
2. The call-site expression is explicit (`f(ref to xs)`). Omitting `ref
to` is a type error that names the required `ref to` spelling.
3. `ref to` requires an addressable, stored origin: a variable, a stored
   field, an array element, or a stored array subobject. A call result, a
   literal array, an optional unwrap temporary, and any other temporary
   are rejected because the reference would dangle.
4. A `text` or `binary` literal has static storage. `ref to "literal"`
   yields a `readonly ref of text` (or `readonly ref of binary`), and a
   bare pure literal may also be passed directly where a `readonly ref`
   of that type is expected (migration rule 2). A writable `ref of text`
   requires a stored variable or other addressable mutable storage.
5. `copy of r` materialises an owned copy of a reference at the call
   site; `copy of x` on an owning value is an explicit deep copy. Neither
   converts implicitly to or from a reference at a parameter boundary.

### 3.3 `ref of T` coverage and operations

1. `ref of T` accepts every value type: numeric types, `bool`, `byte`,
   `char`, `pointer`, `text`, `binary`, arrays, structs, enums, optionals,
   and lexicons.
2. `ref of ref of T`, `ref of view of T`, and `ref of void` are rejected
   with a diagnostic naming the restriction.
3. `ref of T?` (an optional target, including an optional array) is
   allowed. The reference addresses the optional's storage slot, observes
   its current presence and payload, and assignment through it follows
   the ordinary optional wrap rule.
4. References continue to be excluded from array element types and
   lexicon value types transitively; a single struct field may hold a
   reference. This preserves deep-copy value semantics for collections.
5. `value at r` reads the target and `value at r = v` writes it through a
   writable reference; `readonly ref` permits reads and rejects every
   write through the reference. `value at` is safe and typed; it is distinct
   from `unsafe value at p` on a raw `pointer`.
6. The representation, freeze, escape, variance, and FFI rules for the
   two reference forms (count-carrying descriptor copy and storage
   address) are stated in LDP-0013 §3.1.4 and §3.1.5. Lexicon content
   mutation through a reference is stated in LDP-0005 revision 33.

### 3.4 Keyword roles after this decision

The `ref` keyword has exactly these roles:

| Role                         | Example                                     | Status                                      |
| ---------------------------- | ------------------------------------------- | ------------------------------------------- |
| Reference type               | `r as ref of T`, `readonly ref of T`        | retained and generalised to all value types |
| Reference creation           | `ref to x`                                  | retained, with literal-as-readonly rule     |
| FFI return ownership marker  | `returns ref of array of i32 of n elements` | retained; not a parameter pass mode         |
| Parameter pass-mode modifier | `fn f(ref xs as T)`                         | **removed**                                 |

The `copy` keyword has exactly these roles:

| Role                                      | Example                       | Status                              |
| ----------------------------------------- | ----------------------------- | ----------------------------------- |
| Parameter copy-acknowledgement annotation | `fn f(copy xs as T)`          | retained; no semantic effect        |
| Call-site copy expression                 | `copy of x`                   | retained                            |
| FFI return ownership marker               | `returns copy array of i32 …` | retained; not a parameter pass mode |
| `copy of T` type constructor              | `var x as copy of T`          | **rejected; not a type**            |

### 3.5 FFI boundary

The FFI return markers `ref` / `copy` / `readonly ref` are ownership
markers on an imported return declaration, not parameter pass modes, and
are unchanged. A `ref of T` parameter is not permitted in an
`export C fn` / `import fn` signature unless the type has a C
representation; a reference value has no C representation, so the
existing rejection remains and points to `pointer` (LDP-0013 §3.3.1).

### 3.6 Migration rules

1. Every `ref <name> as T` parameter declaration becomes a parameter whose
   type is `ref of T` (or `readonly ref of T` where the callee only
   reads), and every call site passes `ref to <arg>`.
2. Every `ref <name> as T` whose callers rely on an addressable argument
   is migrated to `ref to <arg>` at the call site; string-literal
   arguments remain valid where the parameter is `readonly ref of text`.
3. The standard library signatures are updated with the rule: read-only
   `text` / `binary` parameters become `readonly ref of T`; mutating
   parameters become `ref of T`; callers pass `ref to x`. In particular
   `openFile`, `writeFile`, `writeBytes`, `parse_float`, `parse_int`, and
   `parse_uint` are re-declared and every call site/test is updated.
4. A function that takes a `ref` parameter of a scalar, struct, enum,
   optional, or lexicon is likewise migrated to `ref of T` and `value at`
   / target projections are used for the mutation.
5. `ParameterPassMode::ByRef` and all compiler behaviour keyed on it are
   removed; `ByValueExplicit` becomes the `copy` annotation and remains
   distinguishable only for the warning.

## 4. Implementation boundary

- **Grammar** (`src/grammar/lale.pest`): remove `kw_ref` from
  `fn_parameter`; keep `kw_copy` as the optional parameter annotation.
  Add the safe `value at` expression and `value at … = …` statement
  (distinct from `unsafe value at`), and the `ref of T` type coverage.
- **AST** (`src/ast/definitions.rs`, `src/ast/builder.rs`, printers,
  visitors): replace `ParameterPassMode` with a two-state by-value / copy
  annotation model or retain only `ByValue` and `ByValueExplicit`;
  remove every `ByRef` path; print the `copy` annotation. Add the
  reference-write AST node and the general reference type.
- **Semantic analysis** (`src/semantic_analysis/analyzer.rs`, traversal
  and lexicon-effect analysis): remove `ref_params`, by-ref argument
  addressability (now governed by `ref to`), `invalidate_ref_passed_vars`
  and `ParameterPassMode::ByRef` checks. Update call-argument checking to
  require `ref to x` for reference-typed parameters; update
  `lexicon_effects.rs` to follow reference-typed parameters instead of
  `param.pass_mode.is_ref()`. Enforce the `copy of T` rejection and the
  `ref of T` coverage rules. Preserve existing diagnostics where the
  wording only changes from “`ref` parameter” to “reference parameter”.
- **Reference semantics** (`src/semantic_analysis`, `src/ir_gen.rs`,
  `src/interpreter.rs`, `src/ir/*`, ABI docs): implement the storage
  reference and `value at` read/write rules, and update the reference
  parameter lowering. The detailed mapping is in LDP-0013 §4.
- **Standard library** (`stdlib/src/*.lale`): update every public
  signature using `ref` parameters (`openFile`, `writeFile`,
  `writeBytes`, `parse_float`, `parse_int`, `parse_uint`, and any other
  occurrence); update tests and `examples/complex.lale`.
- **Tooling**: `src/printers/ast.rs`, `lale-lsp/src/server.rs`, and
  `src/bin/validate.rs` (grammar coverage) follow the removed modifier
  and the new reference forms.
- **Docs**: `doc/lale.md` (Parameter Passing, References as Parameters,
  References to Arrays, Lexicons), `doc/ARCHITECTURE.md` (§4.5.5 memory
  safety, §5.14 raw pointers, §5.14d parameter passing),
  `doc/stdlib.md`, `AGENTS.md`, `doc/TODO.md` (the pass-mode notes and
  the `[T-038]` / `[T-058]` / optional-wrap / seed-alias entries), and
  `doc/roadmap.md` (row 16 and the 2.0.0 read-only-reference row).
- **Not touched**: the array ownership model and view layer (LDP-0013);
  lexicon semantics (LDP-0005 revision 33); raw pointers and pointer
  arithmetic; numeric/unit rules; optionals, error stack, module system,
  and FFI return markers. No new `.unwrap()` / `.expect()` in production
  paths.

## 5. Alternatives considered

| Alternative                                                                                    | Outcome                                                                                                                                                                                                                                                          |
| ---------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Keep pass-mode `ref` and add a call-site marker** (LDP-0011 Option A)                        | Solves the call-site asymmetry but keeps two aliasing mechanisms, two grammars, and two keyword roles. Rejected in favour of unification.                                                                                                                        |
| **Rename the pass-mode keyword (`inout` / `mut` / `alias`)** (Option C)                        | A keyword cleanup; the call site would still be unmarked. Rejected because the aliasing asymmetry remains.                                                                                                                                                       |
| **Hybrid: `ref of T` for arrays/text/binary, residual alias modifier for the rest** (Option D) | Two mechanisms remain, each with a domain. Rejected because the language would still need a second non-owning form and two mental models.                                                                                                                        |
| **Full unification** (Option B — adopted)                                                      | One reference type covers all value types; every parameter is by value; the caller writes `ref to x`; `copy` is only an annotation. Requires generalising references, adding `value at`, and restating LDP-0003 in LDP-0013.                                     |
| **`copy of T` as a parameter type/annotation**                                                 | Rejected. `copy of T` is not a type; `copy` already names the definition-site annotation and `copy of x` the call-site operator. A type-shaped passing annotation would raise unanswerable questions (`var x as copy of T`, `array of copy of T`, `#type of x`). |
| **Move the warning to call sites and use caller-side `copy of x`**                             | Rejected. A per-call warning is noisy, and the copy cost is determined by the definition; the callee's `copy` annotation already acknowledges it.                                                                                                                |
| **Keep `ref` parameters for scalars/structs and add only `ref of T` for arrays**               | Rejected. It leaves the implicit alias for the exact types that motivated the problem and contradicts the single-mechanism goal.                                                                                                                                 |
| **Forbid `ref of T` on optionals and restrict `ref to` to variables only**                     | Rejected. It would lose optional mutation that pass-mode `ref` provided and would prevent useful field/element references; the storage-reference representation handles both safely.                                                                             |

## 6. Consequences

**What becomes easier.** Aliasing is visible at every call site
(`f(ref to x)`). One `ref` type serves arrays, `text`, `binary`, scalars,
structs, enums, optionals, and lexicons. The keyword has one meaning as a
type/creation form; `copy` is a plain annotation; the pass-mode analysis
machinery disappears from the semantic analyzer and IR lowering.

**What becomes harder.** The change is pre-1.0 and touches the grammar,
AST, semantic analysis, IR, interpreter, standard library, tests,
examples, LSP, and documentation. Callers must write `ref to` where they
previously wrote a bare variable. Standard-library signatures change.
`ref to` on a literal is read-only, so mutating text/binary needs a stored
variable. The general reference representation and `value at` must be
implemented in both interpreter and AOT paths. LDP-0003's full amended
decision is restated in LDP-0013, and LDP-0005's `ref`-parameter rules
are revised in place.

**What becomes impossible or postponed.** Implicit pass-by-reference with
no call-site marker; the `ref` parameter modifier; a `copy of T` type;
`ref of ref of T` and `ref of view of T`; references as array elements or
lexicon value types (transitive exclusion remains); a writable `ref to` a
literal; a reference escaping its function. Storage references are
address-based and therefore do not freeze their origin; count-carrying
references keep the existing freeze and escape rules. Compiler-inferred
read-only references remain deferred to 2.0.0.

## 7. Acceptance criteria

| #   | Requirement                                                                                                                                                                                                                                | Verification           |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------- |
| 1   | No parameter pass mode exists; `fn f(ref xs as i32)` does not parse or is rejected with a diagnostic naming `xs as ref of i32` and `ref to` at the call site                                                                               | parser/semantic test   |
| 2   | Every parameter is by value; `copy xs as T` is accepted and silences the definition-site aggregate-copy warning; unannotated aggregate parameters still warn once at the definition                                                        | semantic/compile tests |
| 3   | `ref of T` is accepted for every value type (numeric, `bool`, `byte`, `char`, `pointer`, `text`, `binary`, array, struct, enum, optional, lexicon) and rejected for `ref of ref of T`, `ref of view of T`, and `ref of void`               | type tests             |
| 4   | `ref of T?` including optional arrays is accepted as a storage reference; absent/present reads and wrapped assignment work through `value at r`                                                                                            | semantic/runtime tests |
| 5   | A caller must write `ref to x` for a reference-typed parameter; passing an owning value without `ref to` is a type error naming the fix                                                                                                    | semantic tests         |
| 6   | `ref to` on a variable/field/element/subobject creates a reference; `ref to` on a call result, array literal, or other temporary is rejected; `ref to "literal"` yields `readonly ref of text` and cannot bind to a writable `ref of text` | semantic tests         |
| 7   | `value at r` reads and `value at r = v` writes through a writable reference; `readonly ref` rejects writes; `value at` is distinct from `unsafe value at` on `pointer`                                                                     | semantic/runtime tests |
| 8   | `copy of T` in a type position is a compile error; `copy of x` remains a call-site owned-copy expression                                                                                                                                   | parser/semantic tests  |
| 9   | The standard library signatures and every affected call site/test compile: `openFile`, `writeFile`, `writeBytes`, `parse_float`, `parse_int`, `parse_uint`, and all scalar/struct/lexicon reference functions                              | build + stdlib/tests   |
| 10  | No `ParameterPassMode::ByRef` path remains in the compiler; reference-parameter checks and `lexicon_effects.rs` key on the reference type                                                                                                  | grep/build/tests       |
| 11  | Interpreter and AOT-plan parity: reference read/write, `value at`, and `ref to` argument behaviour have the same semantic tests on both execution paths                                                                                    | parity test plan       |
| 12  | `doc/lale.md`, `doc/ARCHITECTURE.md`, `doc/stdlib.md`, `AGENTS.md`, `doc/TODO.md`, and `doc/roadmap.md` are updated as listed in §4                                                                                                        | documentation review   |

## 8. Open points

| #   | Open point                                                                                                                      | State                                                                                                                                                                                                |
| --- | ------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| O1  | Detailed representation, freeze, escape, variance, FFI, and acceptance rules for the general reference type in arrays and views | Out of scope — carried by the companion **LDP-0013** (complete restatement of LDP-0003); this record sets the core parameter rule it adopts.                                                         |
| O2  | Lexicon content mutation, traversal analysis, and criteria that mention `ref` parameters                                        | Out of scope — carried by **LDP-0005** revision 33 (revised in place); it adopts the reference model of this record and LDP-0013.                                                                    |
| O3  | Whether `copy of T` is a type or annotation                                                                                     | Resolved — rejected as a type; `copy` remains the definition-site annotation and `copy of x` the call-site operator (§2, §3.1, §5).                                                                  |
| O4  | Whether literals can be passed to a reference parameter                                                                         | Resolved — `ref to "literal"` yields `readonly ref of text`/`binary`; writable references require stored mutable storage (§3.2 rule 4).                                                              |
| O5  | How the aggregate-copy warning is suppressed                                                                                    | Resolved — the definition-site `copy` annotation; caller-side `copy of x` does not silence it (§3.1 rule 5).                                                                                         |
| O6  | Which `TODO.md` and `roadmap.md` entries are affected                                                                           | Resolved — the implementation boundary lists the pass-mode notes and the `[T-038]` / `[T-058]` / optional-wrap / seed-alias entries, plus roadmap row 16 and the 2.0.0 read-only-reference row (§4). |
