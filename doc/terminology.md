# Lale Terminology — An Illustrated Guide

> **Terminology standard for Lale documents; non-normative for language rules.**
> This document explains the terminology used by Lale's normative documents.
> The terminology defined here — especially the glossary in §7 — is the
> project's terminology standard for prose about Lale (see
> [1.3](#13-terminology-standard-for-lale-documents)). The document does
> **not** define or freeze any language rule, and its Lale examples and
> explanations are illustrative: they may lag behind the current compiler, the
> user guide, or an accepted design record.
>
> Where this document and a normative source disagree about a rule, the
> normative source wins. The authoritative sources are the
> [Lale User Guide](lale.md), [ARCHITECTURE.md](ARCHITECTURE.md),
> [ABI_SPECIFICATION.md](ABI_SPECIFICATION.md),
> [IR_SPECIFICATION.md](IR_SPECIFICATION.md), and the accepted or current LDPs
> in [`doc/proposals/`](proposals/).

## Contents

1. [What this document is for](#1-what-this-document-is-for)
2. [Values, variables, bindings, and storage](#2-values-variables-bindings-and-storage)
3. [Copy, move, assignment, and rebinding](#3-copy-move-assignment-and-rebinding)
4. [References, origins, and aliases](#4-references-origins-and-aliases)
5. [Ownership and references at the address level](#5-ownership-and-references-at-the-address-level)
6. [Receivers, operands, origins, and evaluation](#6-receivers-operands-origins-and-evaluation)
7. [Glossary](#7-glossary)
8. [Where the normative rules live](#8-where-the-normative-rules-live)

## 1. What this document is for

Lale's specifications use a small set of lower-level terms repeatedly:

- _variable_, _binding_, _storage slot_, _origin_;
- _value_, _descriptor_, _buffer_, _pointer field_;
- _copy_, _move_, _moved-from_, _reassignment_, _rebinding_;
- _reference_, _reference value_, _reference variable_, _alias_;
- _receiver_, _receiver evaluation_, _operand expression_, _capture_;
- _owning value_, _owner_, _destructor_, _non-owning access_, _payload_;
- _static storage_, _stack frame_, _heap storage_, _value storage_.

Sections 2–4 explain the terminology using diagrams. Section 5 works through
concrete 64-bit addresses to show what ownership, cleanup, and references mean
in memory. Sections 6–8 cover receivers and evaluation, the glossary, and the
normative sources.

These terms are usually explained where they first matter — in a chapter about
arrays, references, lexicons, or the compiler — rather than collected in one
place. This guide collects them and illustrates them with annotated examples.

It is **not** a substitute for the normative documents, and it is not a
compiler-architecture tutorial. It covers only the concepts needed to read
statements about how Lale programs behave.

### 1.1 Relationship to other languages’ terminology

Many terms in this guide are standard compiler or systems-programming
vocabulary: **value**, **variable**, **binding**, **static storage**, **stack**,
**heap**, **copy**, **move**, **ownership**, **destructor**, **lvalue/rvalue**
(in their general “named place vs temporary” sense), **constant folding**, and
**lowering** are familiar to experts in C++, Rust, Python, and compiler work.
Their _meanings are not identical across those languages_, and some terms are
Lale-specific:

- **Move:** C++ move construction usually transfers resources and leaves the
  source valid but unspecified (destruction still runs); Rust moves invalidate
  the source and forbid reading it; Python assignment binds a name to an object
  reference without an implicit deep copy or a moved-from state. Lale uses the
  descriptor-copy + moved-from model described in this guide.
- **Reference vs. borrow:** Lale deliberately calls its non-owning type a
  **reference**, not a borrow (`ARCHITECTURE.md` §5.14), and the terminology
  standard avoids _borrow_ and _borrowing_ for Lale concepts; use **reference**
  and **take a reference**. C++ references bind once and cannot be rebound to
  another object; Rust borrows carry lifetime rules; Python has no reference
  type. Lale reference variables can be rebound, and Lale's `ref of T` rules
  are its own. Older records (for example accepted LDP-0003) may still use
  _borrow_ descriptively.
- **Descriptor:** in Lale this is a fixed-size runtime record (for an array,
  `text`, or `lexicon`). Python's “descriptor protocol” and an OS “file
  descriptor” are unrelated concepts.
- **Lale-specific terms:** **origin**, **origin slot**, **receiver-first**,
  **freeze**, **taken mark**, **liveness obligation**, **stack lowering**, and
  **storage reference** have Lale-defined meanings; do not assume another
  language uses them the same way.
- **Python and memory placement:** Python does not specify Lale's static/stack/
  heap model; CPython uses frames and heap-allocated objects, and module globals
  live in a module dictionary. The stack/heap/static vocabulary is most directly
  applicable to systems languages such as C, C++, Rust, and Lale.

Use this guide to read Lale's own records. For another language, read that
language's specification: the terms overlap, but the guarantees differ.

### 1.2 Status conventions

The guide uses three status labels; they can overlap:

- **Established** — defined by accepted normative documents: the
  [Lale User Guide](lale.md), [ARCHITECTURE.md](ARCHITECTURE.md), the
  specifications, and accepted LDPs such as
  [LDP-0003](proposals/LDP-0003-dynamic-arrays-and-views.md). These are the
  1.0.0 baseline.
- **Proposed** — defined by a current draft LDP, but not yet accepted. Examples
  using `ref of lexicon`, general `ref of T`, or no parameter pass modes follow
  draft
  [LDP-0012](proposals/LDP-0012-parameter-passing-and-alias-explicitness.md),
  [LDP-0013](proposals/LDP-0013-dynamic-arrays-views-and-general-references.md),
  and [LDP-0005](proposals/LDP-0005-lexicon-container.md); they are **Proposed**
  (not yet accepted into the 1.0.0 baseline) and **Implemented** by the current
  compiler.
- **Implemented** — supported by the current compiler/interpreter. Implementation
  can lag both accepted and proposed documents. LDP-0005, LDP-0012, and LDP-0013
  are accepted; the compiler implements their reference-receiver, no-pass-mode,
  and general-reference behaviour, while `implemented` remains pending further
  testing. Examples in this guide are illustrative and may lag current
  implementation.

When a later revision of a normative document changes a rule, the normative
document wins (see [8](#8-where-the-normative-rules-live)).

### 1.3 Terminology standard for Lale documents

The terminology defined in this document — especially the glossary in
[7](#7-glossary) — is the **terminology standard** for all current Lale
documents: the user guide, architecture, specifications, standard-library
reference, roadmap, backlog, README, CONTRIBUTING, and draft LDPs.

- **Scope.** It governs words, not rules. Where a term's definition and a
  normative source disagree about how Lale behaves, the normative source wins
  for the rule and this guide is corrected as stale. The terminology standard
  never overrides the semantics of `lale.md`, `ARCHITECTURE.md`, the
  specifications, or accepted LDPs.
- **Preferred usage.** Use **reference** (and _take a reference_) for Lale's
  non-owning `ref of T`; do not use _borrow_ or _borrowing_ as a Lale term. Use
  **reference value** and **reference variable** in precise prose rather than
  _handle_. The language construct is `type`; _struct_ remains an acceptable
  explanatory synonym when the emphasis is on the composite shape of several
  members.
- **Proposed terms.** A term marked **Proposed** in
  [1.2](#12-status-conventions) names a proposed concept; the terminology
  standard fixes the name only for as long as the proposal uses it.
- **Frozen records.** Accepted and implemented design records are frozen
  (LDP-0001 §4.1) and are not rewritten for terminology; withdrawn records are
  kept for the record. They may contain legacy terms, especially _borrow_ in
  accepted LDP-0003; read those as _take a reference_.
- **Other vocabulary.** References to other languages (for example Rust's
  borrow checker), literal Rust APIs such as `RefCell::borrow`, compiler code
  identifiers such as `borrowed_bindings`, and quotations of historical text
  keep their own wording.

When an accepted LDP or specification changes a concept covered here, update
this guide alongside the change (see [8](#8-where-the-normative-rules-live)).

## 2. Values, variables, bindings, and storage

### 2.1 Source names and runtime storage

A Lale program exists in two connected worlds:

- **Compile time.** The compiler records names, types, scopes, and other
  metadata in its symbol tables. This metadata describes a variable; it is not
  the variable's runtime value.
- **Runtime.** A variable has a **storage slot** — a concrete place in memory
  that holds its current value. Module-level variables live in global storage;
  function-local variables live in the function's local frame (typically a
  stack slot).

For this guide, variables are classified by their enclosing context as
**global** or **function-local**; a test suite provides a global-like context
inside the suite. Scope determines where a name is visible, not where or how
long its storage lives — storage duration and location are described in
[2.3](#23-where-variables-and-data-live). Every **fresh binding** creates a
name-to-slot association for a new variable. Function parameters and loop
variables get fresh bindings of their own.

| Term               | Meaning in this guide                                                                                                                                       |
| ------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **variable**       | A named storage object, for example `registry` or a function parameter.                                                                                     |
| **binding**        | The association between a name and its storage slot, or (as a noun) the named storage itself. Usually created once when `var` is declared or a call begins. |
| **storage slot**   | The memory location holding a variable's value.                                                                                                             |
| **owning binding** | A variable, field, or element that owns its payload buffers and is responsible for releasing the heap-owned ones.                                           |
| **origin**         | The storage location a reference points at. The variable at that location is the **origin variable**, and its slot is the **origin storage slot**.          |

A declaration such as `var registry as lexicon of text to i64 = {"a": 1}`
creates the variable `registry`, its binding, and its storage slot. Assigning
`registry = {"b": 2}` later writes a new value into that **same** slot. It does
not move the name to another slot. That is **reassignment**, not rebinding.

### 2.2 What a slot contains: values, descriptors, and buffers

The value stored in a slot depends on its type:

- A scalar such as `i64` or `f64` is stored directly in the slot.
- An owning container value — an `array of T`, `text`, `binary`, or `lexicon` —
  is stored as a **descriptor** in the slot. A descriptor is a small,
  fixed-size record that owns its **payload** logically: zero or more
  **buffers**, normally separately allocated on the heap (see
  [2.3](#23-where-variables-and-data-live) for static and stack-lowered cases).
  The variable-length contents stored in those buffers — the elements, text
  bytes, or lexicon entries and index table — are the payload.
- A composite value — a Lale `type` (called a struct in compiler/ABI prose), an
  `enum`, or an optional `T?` — is stored inline in the slot. Its fields may
  include descriptors; an `inline array` field is embedded in its containing
  value.

A descriptor owns its payload **logically**, but only **heap-owned** buffers are
released through the allocator; static and stack-lowered buffers are
**non-heap** and are never passed to the allocator (see
[5.1](#51-what-owning-means-operationally)).

The descriptor is the value. It is **not itself a pointer**. Some fields inside
it are pointers to the buffers it owns (normally heap-allocated; see
[2.3](#23-where-variables-and-data-live) for static and stack-lowered cases).

```text
registry (module-level variable)
┌───────────────────────────────────────────────┐
│ storage slot: 56-byte lexicon descriptor      │
│   entries ──────────────────────────────┐     │
│   live, used, entries_capacity           │     │
│   index ────────────────────────────┐    │     │
│   index_capacity, index_used         │    │     │
└──────────────────────────────────────┼────┼─────┘
                                       │    │
                                       │    └──► entry buffer (heap)
                                       └───────► index buffer (heap)
```

The exact layouts and sizes are normative in
[ABI_SPECIFICATION.md](ABI_SPECIFICATION.md) and the relevant LDPs. For
orientation on the 64-bit hosts supported by Lale 1.0.0:

| Type                             | What the variable's slot holds                                                                                                                 | Payload buffers (normally heap)                                     |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| scalar (`i64`, `f64`, …)         | the bits of the value                                                                                                                          | none                                                                |
| rank-1 `array of T`              | a 32-byte descriptor `{ ptr, rank, count, capacity }`                                                                                          | element buffer (heap by default; static or stack-lowered as noted)  |
| `text`                           | a 24-byte descriptor `{ ptr, bytes, chars }`                                                                                                   | UTF-8 byte buffer (heap for owned values; literal bytes are static) |
| `binary`                         | a 16-byte descriptor `{ ptr, bytes }`                                                                                                          | byte buffer (heap for owned values; literal bytes are static)       |
| `lexicon of K to V`              | a 56-byte descriptor with counters and two buffer pointers                                                                                     | entry buffer and, when needed, index table (always heap)            |
| `ref of T` / `readonly ref of T` | an 8-byte reference value: a pointer to a descriptor copy (count-carrying target) or to the origin storage slot (storage target); owns nothing | none                                                                |
| `type` (struct), `enum`, `T?`    | inline fields / discriminant + payload / presence flag + value; no descriptor of its own                                                       | payload buffers owned by nested fields, if any                      |

Two consequences follow:

- **Moving** an owning value transfers its descriptor and the buffers it owns.
- **Deep copying** an owning value creates a fresh descriptor and fresh buffers,
  recursively copying whatever the value owns.

The descriptor stays at the variable's slot address when the container grows or
its buffers are replaced. Only the pointer fields _inside_ the descriptor
change. This is why a **storage reference** to that slot remains valid across
content mutation of a lexicon (see [4.2](#42-two-representations-of-a-reference)).

### 2.3 Where variables and data live

At the language level, a **variable** lives in **value storage**: a global
(static) slot or a function’s stack frame (or, as a compiler optimisation, in a
register). When the variable holds an owning container, its **descriptor** lives
in that value storage while its **payload buffers** may live elsewhere — on the
heap, in static storage, or in a stack frame. **Value storage** refers
specifically to the storage holding a variable’s own value or descriptor, not to
all memory containing values owned by that variable.

| Storage area                        | Lifetime                   | What lives there in Lale                                                                                                                                                                                                                                                                                                                                                                                            |
| ----------------------------------- | -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Static storage** (global storage) | Whole program run          | Module-level variables: scalars directly, container descriptors in their global slots. A compile-time-constant module-level array may have its descriptor and entire payload baked into static data. String/binary literal bytes are immutable static data. The executable image is loaded into memory once and the static items are its per-run home.                                                              |
| **Stack storage** (frame storage)   | One function call          | Function-local variables and parameters: scalars, composites, and descriptors. A local array whose element count is provably constant and whose payload does not escape may have its element buffer placed in a frame slot by the count-never-changes stack lowering (LDP-0013 §6.1.3; `ARCHITECTURE.md` §4.12). Each call has a fresh frame; stack addresses differ per invocation but stay fixed within the call. |
| **Heap storage**                    | Until freed or program end | Compiler-managed payload buffers: array element buffers, `text`/`binary` bytes, lexicon entry and index buffers, and nested payloads they own. Also memory obtained with explicit `allocate()` and released with `release`. Allocated at runtime; addresses are chosen by the allocator and may change when a buffer is reallocated.                                                                                |
| **Registers / SSA values**          | Compiler-managed           | An implementation optimisation, not a separate source storage class. Primitives, composites, or descriptors may be held in virtual SSA values and machine registers between operations. A value whose address is taken (`ref to`, `pointer to`) must exist in addressable storage for its lifetime.                                                                                                                 |
| **Inline inside a container**       | Same as its container      | `type` fields (structs), array elements, and `inline array of T` elements are embedded in their containing value’s storage; they are not a separate allocation. Their location follows the container (stack, static, or heap payload).                                                                                                                                                                              |
| **Foreign / FFI memory**            | Foreign side               | Buffers reached through a raw pointer or an FFI-returned reference. They are not a Lale variable storage class; ownership and release follow the foreign allocator’s contract.                                                                                                                                                                                                                                      |

> **Thread-local storage.** The compiler’s symbol table reserves a
> `StorageClass::ThreadLocal` value for a future multi-threading model, but it is
> not implemented: 1.0.0 is single-threaded and every symbol uses `Default`
> (`ARCHITECTURE.md` §4.5.3). Language-level storage for variables is therefore
> global (static), stack/frame, or heap payload, with registers as an
> implementation optimisation.

#### 2.3.1 Static storage and the executable image

**Static storage** is memory reserved for the whole run of the program. On a
typical platform the compiler and linker place static objects in sections of
the executable or object file:

- **read-only data** (for example `.rodata`) for immutable constants and literal
  bytes;
- **initialised writable data** (for example `.data`) for mutable globals with
  non-zero initial values;
- **zero-initialised writable data** (for example `.bss`) for globals that start
  with no explicit non-zero bytes. `.bss` typically occupies no file bytes but
  does reserve memory once the program is loaded.

When the program starts, the loader maps these sections into the process’s
address space (and may relocate them or choose a randomised base address).
From then on the static variable lives in that loaded program memory — not on
the call stack and not in the heap — and its slot lasts until the program exits.
The exact sections and placement rules are platform and linker details, not part
of the Lale language contract; an immutable global may be placed in read-only
storage, and the absolute address may change between runs under ASLR while
remaining fixed for the run.

> **Interpreter note.** This executable-image description applies to a compiled
> or native platform. Lale’s interpreter models the same logical split in its
> own memory manager: module-level variables occupy global storage, function
> locals occupy call-frame storage, and payload buffers are heap allocations.
> No OS executable image is loaded, but the distinction between static/global,
> stack/frame, and heap storage is the same.

For example, a module-level scalar:

```lale
1 | var foo as i32 = -3       // module-level variable in static/global storage
```

`foo` occupies one 4-byte global slot in static storage; it is **not** created
on the stack on each call and **not** allocated on the heap. Its initial value
is part of the module’s static data and is present from program load until exit.
When a module-level variable is an owning container, the same split applies:

- **Global constant array:** for a compile-time-constant `array of i32 = [10,
20, 30]`, the descriptor and the three elements can be baked whole into static
  storage; a later `grow` copies the payload to a heap buffer and updates the
  descriptor in its global slot (LDP-0013 §2.1.6).
- **Global lexicon:** the 56-byte descriptor lives in the global slot, but a
  lexicon is never folded into static data. Its entry and index buffers are
  allocated on the heap when the module is loaded, before top-level code runs;
  program-end cleanup destroys the descriptor and frees those buffers
  (LDP-0005 criterion 27).
- **Function-local container:** its descriptor lives in the call’s stack frame;
  its payload is heap-allocated by default, except that an eligible local array
  may use the stack-lowered frame slot described above.

## 3. Copy, move, assignment, and rebinding

### 3.1 Named places and temporaries

Two kinds of expressions matter for these terms:

- **Named place** (also called an **lvalue**): an expression that designates
  stored storage — a variable, a field, or an array element. It has an address.
- **Temporary** (also called an **rvalue**): a value with no name of its own —
  a function result or other expression result. It is not an addressable
  storage location. (A literal in an initialiser is constructed directly in its
  destination slot rather than as a separate temporary copy.)

Lale has **copy semantics for named places** and **move semantics for
temporaries and returns**. Both coexist:

| Form                                 | Effect                                                                                       | Term                                |
| ------------------------------------ | -------------------------------------------------------------------------------------------- | ----------------------------------- |
| `var b as T = a` (`a` is a name)     | `b` receives a deep copy; `a` is untouched                                                   | copy (initialisation)               |
| `var b as T = make()`                | the result of `make()` is moved into `b`; the heap payload is not copied                     | move (initialisation)               |
| `a = b` (`b` is a name)              | a deep copy is stored in `a`'s existing slot; `a`'s old value is released                    | deep-copy assignment (reassignment) |
| `a = make()`                         | the result is transferred into `a`'s existing slot; `a`'s old value is released              | move assignment (reassignment)      |
| `f(a)` for a by-value parameter      | the new parameter binding receives a deep copy                                               | copy (parameter passing)            |
| `f(make())` for a by-value parameter | the new parameter binding receives the temporary by move                                     | move (parameter passing)            |
| `return a` from a local owning value | ownership transfers to the caller; `a` becomes **moved-from**                                | move (return)                       |
| `return global` (owning value)       | the caller receives an owned heap copy, because the global's storage must not be transferred | copy (return)                       |
| `copy of a`                          | produces an owned copy as a temporary expression                                             | explicit copy                       |
| `r2 = r1` for reference variables    | `r2` receives the reference value from `r1`; its target changes                              | reference rebinding                 |

**Type caveat.** The deep-copy rows apply to owning values. For scalars, copying
and initialisation copy the bits of the value; for reference-typed variables,
the reference value is copied (an 8-byte pointer to a descriptor copy or to the
origin's storage slot) and the target’s payload is not deep-copied.

### 3.2 A worked example

Line numbers in the code are the ones referenced below.

```lale
 1 | fn make() returns array of i32
 2 |     var xs as array of i32 = [1, 2, 3]      // declaration creates the binding and its slot
 3 |     return xs                               // return moves ownership to the caller; xs is MOVED-FROM
 4 | end fn
 5 |
 6 | fn demo() returns nothing
 7 |     var a as array of i32 = make()           // initialise from RVALUE: MOVE into a
 8 |     var b as array of i32 = a                // initialise from LVALUE: deep COPY into b
 9 |     a = make()                               // reassign from RVALUE: old a released; result MOVED in
10 |     a = b                                    // reassign from LVALUE: deep COPY into a
11 |     var c as ref of array of i32 = ref to a  // reference variable c addresses origin a
12 |     c = ref to b                             // REBIND c: c's slot is unchanged, its origin is now b
13 | end fn
```

- **Line 2** creates a fresh binding for `xs`; its slot holds the array
  descriptor in `make`'s local frame. The literal is constructed in place.
- **Line 3** returns the local array. Ownership moves to the caller; `xs` is
  **moved-from**. A moved-from heap-owning variable may not be read, and cleanup
  must not free its buffers again. At line 4 the frame is discarded.
- **Line 7** binds the temporary returned by `make()` to `a` by **move** — one
  allocation, no duplicate.
- **Line 8** binds from the named place `a` by **deep copy**: `b` has a fresh
  descriptor and a fresh element buffer.
- **Line 9** is **reassignment**: `a`'s old value is released and the new
  temporary is moved into the same slot.
- **Line 10** is reassignment from a named place: a deep copy of `b` is made and
  stored into `a`'s slot; `a`'s old value is released.
- **Line 11** creates the reference variable `c`, whose value refers to the
  origin variable `a` and its slot. Creating a reference copies no array
  payload.
- **Line 12** rebinds `c`: the reference variable’s slot stays where it is, but
  the reference value it contains now designates `b` instead of `a`. This does
  not change `a`, `b`, or any array contents.

Two important clarifications:

- **A function return is a move, not a rebinding.** The callee does not point
  its variable at the caller's storage; ownership leaves the local variable and
  the caller receives an owned result. Returning a module-level/global owning
  value (array, lexicon, etc.) instead produces a heap copy and leaves the
  global untouched; a global scalar is simply copied.
- **A call creates fresh parameter bindings.** The callee does not receive the
  caller's variable itself. Passing a named value by value copies it into the
  new binding; passing a temporary moves it into the new binding. A reference
  parameter receives a copied **reference value**, not the caller's variable
  slot.

## 4. References, origins, and aliases

### 4.1 Reference values

A **reference** is Lale's non-owning typed value that points at a value owned by
someone else. In the implementation it is always an **8-byte reference value**
(one pointer-sized word); what that pointer designates depends on the target
type — a materialised copy of the target's descriptor, or the origin's storage
slot (see [4.2](#42-two-representations-of-a-reference)).

- Its type is written `ref of T` (for example `ref of array of i32`).
- A reference value is created with `ref to x`, where `x` is an addressable,
  stable storage location (a variable, field, or element). A temporary is not a
  valid origin.
- A reference owns nothing and copies no payload. It does not free its target.
- The **origin** is the storage location it refers to; the variable at that
  location is the **origin variable**.
- The precise terms are **reference value** (the value stored) and **reference
  variable** (a variable whose value is a reference). _Handle_ is not used for
  Lale references in current documents; older records may use it (see
  [1.3](#13-terminology-standard-for-lale-documents)).

Under Lale 1.0.0 reference rules (accepted
[LDP-0003](proposals/LDP-0003-dynamic-arrays-and-views.md); restated in draft
[LDP-0013](proposals/LDP-0013-dynamic-arrays-views-and-general-references.md)
and implemented by the current compiler), a reference value cannot escape the
function that creates or receives it. `readonly ref of T` restricts writes
through the reference; it denies writes through the holder, not necessarily
changes made by the origin's owner or another writable reference. There is no
runtime bit in the 8-byte reference value.

### 4.2 Two representations of a reference

A reference value is always an **8-byte pointer** in the implementation
(`IrType::Reference`, `ABI_SPECIFICATION.md` §2). The target type determines
what that pointer designates (normative: LDP-0013 §3.1.4):

| Target type                                                                       | What the 8-byte reference value points at                                                                                                                                                                                                                                               | What the reference variable's slot holds |
| --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| count-carrying targets: `array of T`, `text`, `binary`                            | a materialised **copy of the target's descriptor** — rank-1 array `{ ptr, rank, count, capacity }`, rectangular `rD` array `{ ptr, rank, count_1, …, count_r }` (no capacity), `text` `{ ptr, bytes, chars }`, `binary` `{ ptr, bytes }`; the payload bytes stay shared with the origin | an 8-byte pointer to that copy           |
| storage targets: scalars, `pointer`, `type` (struct), `enum`, `T?`, and `lexicon` | a **storage reference**: the address of the origin's storage slot                                                                                                                                                                                                                       | an 8-byte pointer to the origin slot     |

The count-carrying descriptor copy is materialised in a frame slot (or a hidden
static global for a static literal); the reference variable's slot holds the
address of that copy, not the descriptor inline. Both representations therefore
occupy the same 8 bytes in the reference variable's slot and in the ABI.

```text
count-carrying reference (array/text/binary)
ar: [ 8-byte pointer ] ──► [ copied descriptor { ptr, rank, count, capacity } ] ──ptr──► origin's element buffer

storage reference (scalar/pointer/type/enum/optional/lexicon)
lr: [ 8-byte pointer ] ──► t's storage slot ──► 56-byte lexicon descriptor ──► entry/index buffers
```

The distinction matters when a reference is used:

- A **count-carrying reference** works through its descriptor copy. It can write
  elements in place but cannot resize or replace the origin, because doing so
  could invalidate the copied descriptor.
- A **storage reference** addresses the origin's single slot. Writes through it
  reach that slot; reassignment of the origin by its owner changes the same
  slot (subject to the freeze rules of the operation in progress). For a
  lexicon, the descriptor stays fixed at the slot address, so content mutation
  — insertion, overwrite, removal, including internal buffer reallocation — is
  possible through a writable reference. Whole-lexicon replacement through the
  reference (`value at lr = other`) is rejected by LDP-0005.

| Operation                                     | Count-carrying array reference                                                             | Lexicon storage reference                         |
| --------------------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------- |
| Non-replacing element/content mutation        | allowed                                                                                    | allowed                                           |
| Internal buffer reallocation (resize)         | forbidden through the reference; origin freeze prevents resizing or reassigning the origin | allowed; the descriptor stays at the slot address |
| Whole-value replacement through the reference | rejected (`value at r = ...`)                                                              | rejected (`value at r = ...`, LDP-0005)           |
| Reference representation                      | 8-byte pointer to a copied descriptor                                                      | 8-byte pointer to the origin slot                 |

### 4.3 A worked reference example

```lale
 1 | var xs as array of i32 = [1, 2, 3]                  // ORIGIN VARIABLE xs; its slot holds an array descriptor
 2 | var ar as ref of array of i32 = ref to xs           // ar: REFERENCE VARIABLE; count-carrying; holds an 8-byte pointer to a copy of xs's descriptor
 3 | ar[1] = 9                                            // allowed: element write goes through the copied ptr
 4 | grow ar by [4]                                       // illustrative compile error: a count-carrying reference cannot resize its origin
 5 |
 6 | var t as lexicon of text to i64 = {"a": 1, "b": 2}  // ORIGIN VARIABLE t; its slot holds the 56-byte lexicon descriptor
 7 | var lr as ref of lexicon of text to i64 = ref to t  // lr: REFERENCE VARIABLE; storage reference; its slot holds the ADDRESS of t's slot
 8 | "c" in lr = 3                                        // allowed: content mutation updates the descriptor at t's slot in place
 9 | value at lr = {"d": 4}                               // illustrative compile error: whole-lexicon replacement through a reference is rejected
```

- **Line 2:** `ar` holds an 8-byte reference value pointing at a materialised
  copy of the descriptor. The copy's `ptr` still points at `xs`'s element
  buffer, so line 3 can mutate an element.
- **Line 4:** resizing is rejected because the original `xs` descriptor must not
  be moved or replaced while a count-carrying reference exists; a copied
  descriptor would go stale.
- **Line 7:** `lr` holds the address of `t`'s storage slot. It does not copy the
  lexicon descriptor.
- **Line 8:** content mutation modifies the descriptor in place at `t`'s slot;
  moving the internal buffers only changes pointer fields inside the descriptor,
  not the descriptor's address.
- **Line 9:** replacing the entire lexicon value through the reference is
  rejected by the lexicon reference rule.

### 4.4 Rebinding a reference vs. reassigning an origin

These two actions are different:

- **Rebinding a reference variable** changes which origin the reference value
  designates. `c = ref to b` in [3.2](#32-a-worked-example) overwrites the
  reference value stored in `c`'s slot. It does not move `c`'s slot and does not
  touch the old or new origin's contents.
- **Reassigning an origin variable** writes a new value into the origin's own
  slot, for example `registry = {"b": 2}`. The origin variable keeps its name
  and slot; its old value is released and a new value is stored.

There is no parameter pass mode: every parameter is a value, a reference
parameter has type `ref of T` (or `readonly ref of T`), and the caller writes
`ref to x` (LDP-0012). Some older documents used “rebind” for replacing a
caller’s owning variable through the removed `ref` pass-mode alias (`xs = other`
inside the callee). Current documents treat that as **whole-origin replacement
through a reference**, not reference rebinding: a count-carrying reference
rejects whole-origin replacement, `value at r = other` is rejected for
count-carrying and lexicon targets, while reference rebinding changes which
origin a reference variable designates. The normative definitions live in
LDP-0013 §3.1.4–§3.1.5, LDP-0012, and the current parameter-passing
documentation.

## 5. Ownership and references at the address level

“Owns” and “references” describe two different questions about a value: _who is
responsible for freeing its memory_ and _who is allowed to access it through a
non-owning reference_. This section makes both concrete with numeric 64-bit
addresses.

> **About the addresses.** The numeric addresses below are invented for
> arithmetic clarity. Real addresses depend on the platform, linker, stack
> layout, address-space randomisation, and allocator. The field offsets and
> widths follow the 64-bit contract in
> [ABI_SPECIFICATION.md](ABI_SPECIFICATION.md) and
> [LDP-0005 §3.7](proposals/LDP-0005-lexicon-container.md). No program may depend
> on particular addresses.

### 5.1 What owning means operationally

An **owning value** is a value for which the compiler emits cleanup. The
**owner** is the storage slot — a variable, field, array element, or temporary —
that currently holds the owning value. The cleanup is called the value’s
**destructor** in this guide: compiler-generated code that finds every heap
buffer the value owns and releases it exactly once. It is not a method that Lale
source code calls.

For a container, the descriptor in the owner’s slot is the map the destructor
follows:

1. read the buffer addresses and counts from the descriptor;
2. recursively destroy owned payload values (for example each entry’s owning
   key and value in a lexicon);
3. free the descriptor’s heap buffers (for a lexicon: the `entries` buffer and,
   when present, the `index` buffer), and leave the slot destroyed.

An empty value has null buffer pointers and zero counts, so its cleanup has
nothing to free. A **moved-from** value is likewise left empty/cleared so its
cleanup is a no-op.

**Logical ownership vs. heap ownership.** An owning value is responsible for the
contents and lifetime of its value, but only buffers classified as **heap-owned**
are released through the allocator. Static and stack-lowered buffers remain part
of an owning value’s payload, but are **non-heap** and are never freed through
the allocator (LDP-0013 §3.1.2).

Ownership changes at these points:

- **Deep copy** (`var u = t`): `u` gets a fresh descriptor and freshly allocated
  buffers. `t` and `u` are both owners, of different memory.
- **Move** (`return local`, binding or passing a temporary):
  1. **Copy the fixed-size value representation** from the source slot to the
     destination slot. For a lexicon this is its 56-byte descriptor; for an
     array, its 32-byte descriptor; for a `type` (struct), its inline fields. The
     buffer pointers inside those descriptors keep the same values.
  2. **Mark or clear the source as moved-from.** Depending on the compiler or
     interpreter representation, the source may be marked unusable at compile
     time, its descriptor may be cleared at run time (for example
     `entries = index = null`, all counters zero), or both. The source slot is
     then available to be rewritten with a fresh value; its cleanup must not
     free the old buffers.

  What is **not** copied or freed is the **heap payload**: the lexicon’s entry
  and index buffers, its keys and values, an array’s elements, or a `text`’s
  bytes remain at the same addresses. Ownership responsibility transfers to
  the destination: the destination is the single owner, and its destructor
  frees those buffers exactly once when it is destroyed. This is what
  **“without copying the heap payload”** means: the variable-length payload is
  not copied, while the fixed-size descriptor or value bytes are. The cost is
  constant and independent of the payload size.

- **Reassignment** (`t = other`): the old value in `t`’s slot is destroyed (old
  buffers freed once), and the new value is stored in the same slot.
- **Scope exit and program exit**: local owners are destroyed when their scope
  ends; module-level owners are destroyed by program-end cleanup.
- **Reference destruction**: a reference value owns nothing, so its cleanup
  frees nothing.

There is an important difference between containers:

- A rank-1 array descriptor is `{ ptr, rank, count, capacity }`. It has no
  “heap-owned” bit. **Heap-owned** buffers are freed by the destructor;
  **non-heap** buffers are never freed by it. A non-heap buffer can be static
  storage or a stack-lowered buffer — a fixed-size local array placed in the
  function’s stack frame as an optimisation — and must never be passed to the
  allocator. Which kind a buffer is, is **out-of-band runtime metadata**
  carried alongside the value, not a field in the descriptor (LDP-0013 §3.1.2).
- A lexicon is never folded into static data or lowered to a stack buffer; every
  lexicon uses its normal runtime representation, with heap buffers owned by the
  descriptor (LDP-0005 IV-1).
- A raw `pointer` owns nothing automatically. `allocate` and `release` are
  explicit programmer operations.

### 5.2 A concrete 64-bit memory map

Consider this function. The line numbers are used in the explanation
immediately after the memory map.

```lale
 1 | fn demo() returns nothing
 2 |     var t as lexicon of text to i64 = {"a": 1, "b": 2}
 3 |     var u as lexicon of text to i64 = t
 4 |     var r as ref of lexicon of text to i64 = ref to t
 5 |     var xs as array of i32 = [1, 2, 3]
 6 |     var ar as ref of array of i32 = ref to xs
 7 | end fn
```

After line 6, an illustrative memory snapshot looks like this (8-byte
pointers, 8-byte `u64`, little-endian; all addresses are invented):

```text
Stack frame of demo()

0x7ffd_0000_0100   t      56-byte lexicon descriptor              OWNER
    +0   entries           0x5555_0000_2000 ──► entry buffer
    +8   live              2
    +16  used              2
    +24  entries_capacity  8
    +32  index             0x0000_0000_0000_0000  (linear mode: no index)
    +40  index_capacity    0
    +48  index_used        0

0x7ffd_0000_0140   u      56-byte lexicon descriptor              OWNER
    +0   entries           0x5555_0000_2200 ──► fresh entry buffer
    +8   live              2
    +16  used              2
    +24  entries_capacity  8
    +32  index             0x0000_0000_0000_0000
    +40  index_capacity    0
    +48  index_used        0

0x7ffd_0000_0180   r      8-byte storage reference                NON-OWNER
    value                  0x7ffd_0000_0100  (address of t's descriptor slot)

0x7ffd_0000_01a0   xs     32-byte rank-1 array descriptor         OWNER
    +0   ptr               0x5555_0000_1000 ──► element buffer
    +8   rank              1
    +16  count             3
    +24  capacity          3

0x7ffd_0000_01c0   ar     8-byte count-carrying reference         NON-OWNER
    value                  0x7ffd_0000_01e0  (address of the descriptor copy)

0x7ffd_0000_01e0   ar copy 32-byte rank-1 array descriptor         descriptor copy (NON-OWNER)
    +0   ptr               0x5555_0000_1000  (same element buffer as xs)
    +8   rank              1
    +16  count             3
    +24  capacity          3

Heap

0x5555_0000_1000   element buffer owned by xs (read/written by ar)
    +0x00  i32 1
    +0x04  i32 2
    +0x08  i32 3

0x5555_0000_2000   entry buffer owned by t (8 slots × 48 bytes = 384 bytes)
    slot 0 at +0x00:  alive=1, hash=opaque, key="a" text descriptor,
                      value i64=1 at +40
    slot 1 at +0x30:  alive=1, hash=opaque, key="b" text descriptor,
                      value i64=2 at +40
    (each key text descriptor points at its own heap byte buffer)

0x5555_0000_2200   entry buffer owned by u
    copied entries in insertion order, with freshly allocated key byte buffers
```

What each line did:

- **Line 2:** allocates the 56-byte descriptor for `t` at `0x7ffd_0000_0100`.
  The literal constructs the descriptor and its entry buffer at
  `0x5555_0000_2000`. The first insertion grows capacity from 0 to 8, so
  `entries_capacity` is 8, `live = used = 2`, and `index` is null because two
  live entries are within `SMALL_LIMIT = 8`. For a `text` to `i64` lexicon each
  entry record is 48 bytes: `alive` at +0 (with padding), `hash` at +8, the
  24-byte key `text` descriptor at +16, and the `i64` value at +40. Each key’s
  bytes live in a separate heap buffer owned through that key descriptor.
- **Line 3:** deep-copies `t` into the new slot `u` at `0x7ffd_0000_0140`. The
  copy has its own entry buffer at `0x5555_0000_2200` (deep copy capacity is
  `max(8, live) = 8`; LDP-0005 §3.7.3) and fresh key byte buffers. Changing `u`
  therefore cannot affect `t`.
- **Line 4:** creates the reference variable `r` at `0x7ffd_0000_0180`. Its
  8-byte value is `0x7ffd_0000_0100`, the address of `t`’s descriptor slot. It
  copies no lexicon data and owns no buffer.
- **Line 5:** `xs` gets a 32-byte descriptor at `0x7ffd_0000_01a0` whose `ptr`
  is `0x5555_0000_1000`. Three `i32` values occupy 12 bytes at that address.
  `xs` is the owner of that element buffer; `capacity = 3` here is illustrative
  (capacity after some operations is not source-visible).
- **Line 6:** `ar` gets an 8-byte reference value at `0x7ffd_0000_01c0`
  pointing at a materialised 32-byte descriptor copy at `0x7ffd_0000_01e0`. The
  copy has the same `ptr` value, `0x5555_0000_1000`. It shares the element bytes
  but owns none of them.
- **Line 7:** when `demo` exits, the cleanup code destroys the local owners:
  `t` frees `0x5555_0000_2000` and its key byte buffers; `u` frees
  `0x5555_0000_2200` and its fresh key buffers; `xs` frees
  `0x5555_0000_1000`. The reference values for `r` and `ar` (and `ar`'s
  descriptor copy) own nothing, so their cleanup frees nothing. Each heap block
  is freed exactly once.

### 5.3 Moves, copies, and reassignments at the address level

- **Deep copy:** `u = t` creates a new descriptor and new buffer addresses.
  Two owners, two sets of buffers, no shared heap data.
- **Move:** physically a move is two steps. Step 1 copies the fixed-size value
  representation (for a lexicon, the 56-byte descriptor) from the source slot
  to the destination slot. Step 2 marks or clears the source as **moved-from**.

  Suppose a local lexicon at `0x7ffd_0000_0500` has
  `entries = 0x5555_0000_4000`, `live = 2`, `used = 2`, `entries_capacity = 8`,
  and is returned into the caller’s destination slot at `0x7ffd_0000_0600`:

  ```text
  Step 1 — copy the 56 descriptor bytes from source slot to destination slot:
      source @ 0x7ffd_0000_0500: entries=0x5555_0000_4000, live=2, used=2, cap=8
      dest   @ 0x7ffd_0000_0600: entries=0x5555_0000_4000, live=2, used=2, cap=8
      heap   @ 0x5555_0000_4000: unchanged (no byte copied, not freed)

  Step 2 — invalidate/clear the source slot:
      source @ 0x7ffd_0000_0500: entries=null, live=0, used=0, cap=0  (moved-from)
      dest   @ 0x7ffd_0000_0600: entries=0x5555_0000_4000, live=2, used=2, cap=8  OWNER
      heap   @ 0x5555_0000_4000: still allocated, same address, now owned by dest
  ```

  The source slot is now free to be rewritten with a fresh value; its cleanup
  does nothing and must not free `0x5555_0000_4000`. The heap buffer is **not**
  released by the move: it remains live in place and is freed once, later, by
  the destination owner’s destructor. Depending on the compiler or interpreter
  representation, marking the source can be a compile-time moved-from state
  and/or clearing the descriptor at run time; the heap-buffer transfer is the
  same in both cases. The number of fixed-size descriptor copies across a call
  or return boundary is an implementation detail of the calling convention,
  but the heap payload is never copied by a move.

- **Reassignment of an owner:** `t = {"x": 9}` releases the old value in `t`’s
  slot (freeing its old entry buffer and old keys) and stores a new descriptor
  in the same slot `0x7ffd_0000_0100`. The address of `t`’s slot does not change;
  the pointer fields inside it do.
- **Reassignment through `t` while `r` exists:** `r` still contains
  `0x7ffd_0000_0100`, so it points at the same slot and observes the new
  descriptor. During an active lexicon operation, freeze rules may reject such
  a reassignment (see [5.4](#54-what-taking-a-reference-means-in-lale)); the addresses
  show why the slot itself remains a stable place to point.

#### 5.3.1 Primitive values vs. descriptor-plus-payload values

A move is only observable when the value owns something. The physical picture
differs sharply between primitives and owning containers:

| Value kind                             | Representation in the slot                                                 | What a move copies                    | What stays at the same address                       | Source moved-from?                                                            |
| -------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------- | ---------------------------------------------------- | ----------------------------------------------------------------------------- |
| `i32` (primitive)                      | 4 bytes inline; no descriptor, heap buffer, or destructor                  | the 4 bytes (like a copy)             | nothing — there is no payload                        | No; the source stays readable; copy and move are physically indistinguishable |
| rank-1 `array of i32`                  | 32-byte descriptor + owned element payload buffer                          | 32 descriptor bytes                   | element buffer and all elements                      | Yes, when a local owning variable is moved                                    |
| `lexicon of text to i64`               | 56-byte descriptor + owned entry and index buffers (keys/values inside)    | 56 descriptor bytes                   | entry buffer, entry records, key bytes, index table  | Yes, when a local owning variable is moved                                    |
| `type` (struct)/enum with owning field | inline bytes including nested descriptors                                  | inline bytes                          | heap payloads reached through the copied descriptors | Yes for heap-owning composites (a value that owns heap data)                  |
| `ref of T`                             | 8-byte reference value: pointer to a descriptor copy or to the origin slot | reference value, if copied or rebound | origin and its payload                               | No; the origin is not moved-from by a reference; references stay non-owning   |

For a primitive `i32`, there is no descriptor and no payload to preserve:

```lale
 1 | fn double_it(n as i32) returns i32
 2 |     return n * 2             // scalar parameter and result are just copied bits
 3 | end fn
 4 |
 5 | fn demo() returns nothing
 6 |     var x as i32 = 7
 7 |     var y as i32 = x         // copies 4 bytes; x stays readable
 8 |     y = double_it(x)         // argument and result are copied
 9 | end fn
```

`x` remains usable at line 8 because `i32` is not a heap-owning type; Lale’s
moved-from tracking applies to variables that own heap data, not to primitives.
There is no cleanup step to suppress and no payload address to preserve.

For a lexicon — and likewise for an array, `text`, `binary`, or an aggregate
containing owning values — the value in the slot is the **descriptor**, while
the **payload** (entries, keys, values, buffers) lives elsewhere:

- **Step 1 copies only the descriptor bytes** (56 bytes for a lexicon). The
  `entries` and `index` pointer fields keep the same heap addresses.
- **Step 2 invalidates or clears the source.** The source cleanup must not free
  the buffers; the destination now owns them.
- The **payload is neither copied nor freed**. Moving a lexicon with 10,000
  entries still copies only its 56-byte descriptor (plus whatever fixed-size
  copies the calling convention makes); the 10,000 entry records remain in
  place. That is why a move is O(1) in descriptor size rather than O(n) in
  payload size, and why the destination’s later destruction is what frees the
  payload.

#### 5.3.2 Move in Lale source, Lale IR, and machine code

The word **move** is overloaded across layers, and the layers must not be
confused:

1. **Lale source-level move.** Ownership transfer of a heap-owning value: copy
   the fixed-size descriptor representation to the destination, invalidate the
   source so its cleanup is a no-op, and leave the heap payload at its
   addresses. This is the meaning in this guide and in LDP-0003 §3.1.2.
2. **Lale IR `Move`.** The IR instruction `Move { dst, src }` (printed as
   `%dst = move %src`) is an ownership primitive, not a hardware instruction. It
   is defined as “`dst` takes over `src`, and `src` is left moved-from so a
   later `Destroy(src)` releases nothing” (`src/ir/instructions.rs`,
   `ARCHITECTURE.md` §4.7). Mechanically an interpreter or AOT backend still
   copies the value representation into `dst` and clears/marks `src`
   (`Value::Null` in the interpreter; a cleared/empty descriptor for a lexicon);
   the heap payload is not deep-copied. The normative phrase **“without copying
   the heap payload”** says exactly that: the fixed-size value representation is
   copied and the source cleared, while the heap payload is neither copied nor
   freed.
3. **Assembly or machine `move`/`mov`.** Instructions such as x86 `MOV` or ARM
   `MOV` copy bits between registers or memory and leave the source unchanged.
   They are physical copies with no ownership, no destructor, and no
   invalidation step. Some intermediate representations use “move” in this
   copy sense too. Lowering a Lale move to a real machine therefore consists of
   machine copy instruction(s) for the descriptor plus whatever bookkeeping or
   clearing makes the source’s cleanup a no-op; an optimiser may remove copies
   that are not needed, but it cannot skip accounting for ownership.

If a document says “move” without qualification, check which layer it is
talking about: a source-level ownership transfer, the Lale IR ownership
primitive, or an assembly `mov` copy.

### 5.4 What taking a reference means in Lale

**Taking a reference** is Lale’s way to express **non-owning access**: reading
or mutating data that someone else owns, without taking ownership and without
transferring the owner’s cleanup responsibility. The type is **reference**
(`ref of T`), created with `ref to x`. Other languages call non-owning access
_borrowing_; Lale deliberately does not use that word for its own concepts (see
[1.1](#11-relationship-to-other-languages-terminology), and note that older
records may still use it). A Lale reference is not a runtime reference-counted
pointer and there is no runtime bookkeeping bit: `taken`, freeze, `readonly`,
and escape rules are compile-time checks.

There are two address-level shapes:

#### 5.4.1 Count-carrying reference: an 8-byte pointer to a copied descriptor

`ar` at `0x7ffd_0000_01c0` is a count-carrying reference to `xs`. Its 8-byte
reference value points at a 32-byte descriptor copy materialised at line 6; the
reference variable's slot holds the address of the copy, not the descriptor
inline:

```text
xs descriptor @ 0x7ffd_0000_01a0: ptr=0x5555_0000_1000, rank=1, count=3, capacity=3
ar reference value @ 0x7ffd_0000_01c0: 0x7ffd_0000_01e0
                 │
                 ▼
copy descriptor @ 0x7ffd_0000_01e0: ptr=0x5555_0000_1000, rank=1, count=3, capacity=3
                                  └── both descriptors point at the same element bytes
```

`ar[2] = 9` uses 1-based indexing, so it computes
`0x5555_0000_1000 + (2 − 1) × sizeof(i32) = 0x5555_0000_1004` and writes the
four bytes for `i32` 9 there. On a little-endian host the bytes change from
`02 00 00 00` to `09 00 00 00`; reading `xs[2]` later loads the same address and
sees 9. No element was copied, and `xs` is still the owner.

Now consider a hypothetical `grow xs by [4]`. For an owning array, growth may
allocate a new buffer at, say, `0x5555_0000_1200`, copy `1, 2, 3` into it,
append 4, store the new pointer and count in `xs`’s descriptor at
`0x7ffd_0000_01a0`, and free the old buffer at `0x5555_0000_1000`:

```text
before grow:  xs.ptr = 0x5555_0000_1000,  copy.ptr = 0x5555_0000_1000
                     │                              │
                     ▼                              ▼
              0x5555_0000_1000               same buffer

after grow:   xs.ptr = 0x5555_0000_1200,  copy.ptr = 0x5555_0000_1000  ← stale!
              old 0x5555_0000_1000 has been freed
```

That is why a count-carrying reference **freezes** its origin: once a reference
to the array is taken, Lale rejects `grow xs`, `shrink xs`, or whole-array
reassignment as compile-time errors for the rest of the function (the
count-carrying `taken` mark is conservative; it does not disappear merely
because `ar` is not used later; LDP-0013 §3.1.4). If an element owns its own
buffer (a `text`, `binary`, or nested array) and a reference to it has been
taken, the element-level freeze rejects replacing that element. The owner keeps
its cleanup duty; the reference keeps its pointer to the non-owning descriptor
copy.

#### 5.4.2 Storage reference: an address of the owner’s slot

`r` at `0x7ffd_0000_0180` is a storage reference to `t`. Its 8-byte value is
`0x7ffd_0000_0100` — the **descriptor slot**, not `0x5555_0000_2000`, the entry
buffer. Suppose an insertion through `r` grows the entry buffer from capacity
8 to capacity 16:

```text
before: t descriptor @ 0x7ffd_0000_0100: entries = 0x5555_0000_2000, cap = 8
        r value       = 0x7ffd_0000_0100

insert reallocates:  entries becomes 0x5555_0000_2400, cap becomes 16;
                     old 0x5555_0000_2000 is copied then freed

after:  t descriptor @ 0x7ffd_0000_0100: entries = 0x5555_0000_2400, cap = 16
        r value       = 0x7ffd_0000_0100  ← still points at the descriptor slot
```

`r` remains valid because the lexicon descriptor is fixed-size and stays at
`0x7ffd_0000_0100`; only the pointer field inside the descriptor changed. This
is why content mutation through a storage reference to a lexicon is permitted
even though it may reallocate internal buffers. Whole-descriptor replacement
through the reference (`value at r = other`) is rejected by LDP-0005. Rebinding
`r = ref to u` would change the 8 bytes in `r`’s slot from `0x7ffd_0000_0100` to
`0x7ffd_0000_0140`; it changes which descriptor slot `r` addresses and leaves
both `t` and `u` untouched.

A `readonly ref of lexicon` uses the same bits; it merely denies write
operations through the holder at compile time. There is no runtime flag in the
8-byte value.

#### 5.4.3 Operation-scoped internal references

The compiler also keeps a captured receiver alive during an operation, for
example in `"c" in t = next_id()`. Conceptually the operation holds an
**internal temporary reference** to the target address `0x7ffd_0000_0100`
while `next_id()` runs. The operation-scoped reference is not a Lale variable,
does not set the count-carrying `taken` mark, and is not stored in the
descriptor. The source-level **liveness obligation** keeps the target alive,
and **freeze** makes reassigning the receiver variable or calling code that
could replace it a compile-time error while operands are being evaluated. The
exact receiver/origin freeze rules are normative in
[LDP-0005 §2.2.1](proposals/LDP-0005-lexicon-container.md) (rev 38); the
current compiler implements them.

| Question                                    | Owning value                                                                       | Reference (non-owning access)                                                                                                                           |
| ------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Who frees the heap buffers?                 | The owner’s destructor, exactly once                                               | Nobody through the reference; the origin’s owner does it                                                                                                |
| What does copying the value/reference copy? | A deep copy: fresh descriptor and fresh buffers                                    | No payload data: an 8-byte reference value (pointer to a descriptor copy for count-carrying targets, or to the origin slot for storage targets)         |
| What happens to the source on a move?       | Source is cleared to moved-from; destination becomes owner                         | The origin is unchanged; reference values are copied or rebound, never moved out of the origin                                                          |
| Runtime bookkeeping                         | Descriptor pointers and counts; array heap/non-heap marker is out-of-band metadata | No reference count and no runtime bookkeeping bit; `taken` and freeze are compile-time                                                                  |
| How long does access last?                  | Until scope exit, overwrite, or move                                               | Static lifetime rules: no escape; a count-carrying reference freezes its origin (and any element it references) for the rest of the function once taken |

## 6. Receivers, operands, origins, and evaluation

### 6.1 The pieces of a lexicon operation

A lexicon operation such as `key in receiver = value` or
`remove key from receiver` has named parts:

| Term                         | Meaning                                                                                                                                      |
| ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| **receiver**                 | The expression after `in` (or after `from` in `remove … from`). It designates the lexicon being read or modified.                            |
| **key expression**           | The expression in the key position. It is an operand expression.                                                                             |
| **value operand expression** | The right-hand side of `key in receiver = value`. It is an operand expression.                                                               |
| **operand expression**       | Collectively, the key and value expressions evaluated while performing the operation.                                                        |
| **receiver evaluation**      | The point where the receiver expression is evaluated. Under Lale’s receiver-first order, this happens before operands.                       |
| **capture**                  | The receiver evaluation establishes the object or value the operation will use. The captured target stays alive and fixed for the operation. |
| **mutation target**          | For a mutation, the captured object on which the insertion, overwrite, or removal is performed.                                              |

### 6.2 A worked operation

```lale
 1 | var registry as lexicon of text to i64 = {"a": 1}   // ORIGIN VARIABLE registry
 2 |
 3 | fn next_id() returns i64
 4 |     return 7
 5 | end fn
 6 |
 7 | fn demo() returns nothing
 8 |     var r as ref of lexicon of text to i64 = ref to registry  // RECEIVER VARIABLE r; its reference value addresses registry's slot
 9 |     "b" in r = next_id()
10 | end fn
```

Line 9 contains all the pieces at once:

- **receiver expression:** `r`
- **key expression:** `"b"`
- **value operand expression:** `next_id()`
- **mutation operation:** insert-or-overwrite key `"b"`

Evaluation order is **receiver-first**, not source order left-to-right:

1. **line 9, receiver evaluation:** `r` is evaluated and its target (the origin lexicon in `registry`'s slot) is captured;
2. **line 9, key evaluation:** `"b"` is evaluated;
3. **line 9, value operand evaluation:** `next_id()` is called and the call body at lines 3–5 runs;
4. **line 9, commit:** the mutation is performed on the captured target.

The same receiver-first rule applies to reads (`key in receiver`), membership
(`key in receiver exists`), removal, and `.elements`. Reads use the captured
receiver value for the lookup; they do not mutate, so their exact evaluation
rules differ from mutations. See LDP-0005 §2.2.1 for the normative statement.

### 6.3 Freeze, liveness, and capture

- **Liveness obligation.** Evaluating the operands can call functions. The
  captured receiver object must remain alive for the whole operation, even if
  an operand expression releases other references to it. A read still completes
  on the captured value; [6.3.1](#631-worked-read-capture) shows how that value
  is preserved and who frees it.
- **Freeze** is a **compile-time source rule**, not a runtime lock and not a bit
  stored in a value. The word covers distinct rules:
  - **Reference freeze (taken freeze).** Taking a count-carrying reference sets
    its conservative `taken` mark: the origin cannot be `grow`n, `shrink`n, or
    reassigned for the rest of the function (LDP-0013 §3.1.4). Storage
    references do **not** set a function-long freeze on their origin; the
    operation-scoped origin-slot freeze below is separate.
  - **Receiver-variable freeze (operation freeze).** For a mutation, the receiver
    variable is frozen from receiver evaluation through the operation's
    completion: reassigning that variable, or calling code that could replace it
    in the analysis's view, is a compile-time error (LDP-0005 §2.2.1). Reads do
    not freeze the receiver; a key expression that reassigns the receiver
    variable is allowed, and the lookup uses the captured value.
  - **Origin-slot freeze (operation freeze for a reference receiver).** For a
    mutation through a `ref of lexicon` reference variable, LDP-0005
    §2.2.1 (rev 38), implemented by the current compiler, freezes the origin
    storage slot from receiver evaluation through the operation's completion:
    replacing the value at that slot during key or value operand evaluation is a
    compile-time error. It is operation-scoped; a storage reference still sets
    no `taken` mark, and reassigning the origin outside the operation is
    allowed. See the reference-receiver discussion below.
  - **Element-level freeze.** A reference to an element that owns its own buffer
    prevents replacing that element while the reference is live (LDP-0013
    §3.1.4).
- For a **compound receiver** such as `arr[i]`, the receiver-variable freeze
  applies to the outer array variable `arr` from receiver evaluation onward,
  and the reference to the selected element activates the **element-level
  freeze** — replacing the captured element during operand evaluation is
  rejected. The details are in LDP-0005 §2.2.1 and LDP-0013 §3.1.4.
- **Reference receivers.** For a receiver that is a **reference variable**,
  the receiver variable itself is frozen by the receiver-variable freeze, and
  for a mutation the origin storage slot it addresses is frozen by the
  **origin-slot freeze** (LDP-0005 §2.2.1, rev 38; implemented by the
  current compiler). Keep the three concepts distinct:

  | Concept                  | Meaning                                                                                                                        |
  | ------------------------ | ------------------------------------------------------------------------------------------------------------------------------ |
  | Receiver-variable freeze | Prevents reassigning the reference variable used as receiver during mutation operand evaluation                                |
  | Origin-slot freeze       | Prevents replacing the owning value at the referenced origin storage slot during mutation operand evaluation (LDP-0005 §2.2.1) |
  | Reference rebinding      | Changes which origin the reference variable designates; not a freeze rule                                                      |

Other terms that appear in the same discussion:

- **taken mark** — a compile-time analysis mark set when a count-carrying
  reference is bound to a variable, parameter, or field. It is not stored in
  the reference value or in a descriptor.
- **internal temporary reference** — a compiler-managed reference held for the
  duration of an operation; one possible implementation of by-reference capture
  for liveness. It is not visible as a Lale reference variable.
- **escape** — a reference value surviving beyond the function that created or
  received it. The per-function escape rule forbids this in Lale 1.0.0
  reference rules (LDP-0003; restated in LDP-0013).

#### 6.3.1 Worked read capture

Consider a read whose key expression reassigns the receiver variable:

```lale
 1 | var t as lexicon of text to i64 = {"a": 1, "b": 2}
 2 |
 3 | fn replace_t_and_key() returns text
 4 |     t = {"b": 99}          // reassigns the receiver variable during key evaluation
 5 |     return "a"              // present only in the OLD lexicon
 6 | end fn
 7 |
 8 | fn demo_read() returns nothing
 9 |     var present as bool = replace_t_and_key() in t exists
10 | end fn
```

Line 9 evaluates in receiver-first order:

1. the receiver `t` is evaluated first and captures the old lexicon
   `{"a": 1, "b": 2}`;
2. the key expression `replace_t_and_key()` runs: line 4 reassigns `t` to
   `{"b": 99}` and releases the old value, and the call returns `"a"`;
3. membership for `"a"` is tested on the **captured** old value, so `present` is
   `true`; testing it against the current `t` would give `false`.

**What is captured and who frees it.** For a plain owning receiver, LDP-0005
permits copy-on-capture for reads. The implementation snapshots the receiver
with `LexiconCopy` before a key expression that contains a function call: the
snapshot owns a fresh descriptor and fresh buffers holding the old entries. The
lookup uses the snapshot; the snapshot is destroyed after the operation. The
assignment at line 4 releases the old `t` value's own descriptor and buffers;
the new `t` owns its own buffers and is freed once at its normal scope end. No
runtime reference count is involved, and no buffer is freed twice.

For a `ref of lexicon` receiver, a raw slot address alone would follow the slot
to whatever value it holds after the key expression. Satisfying the captured-
value rule therefore requires snapshotting the old value or an equivalent
capture that preserves it, not merely deferring destruction. For a **mutation**
through such a receiver, the implemented origin-slot freeze of LDP-0005
§2.2.1 (rev 38) freezes the origin storage slot from receiver evaluation through
completion, so a key or value operand cannot replace the value at that slot; a
read does not freeze the slot (criterion 10), so its implementation still must
preserve the captured value across operand evaluation.

## 7. Glossary

| Term                                   | One-line meaning                                                                                                                                                                                                                                                                                           |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **alias**                              | A second name or path that reaches the same storage. A reference is an explicit alias; another variable's reference or pointer can also alias.                                                                                                                                                             |
| **binding**                            | The association of a name with a storage slot; also (as a noun) the named storage itself. A fresh binding is created by a declaration, call, or loop iteration.                                                                                                                                            |
| **borrow (avoid)**                     | Rust/other-language term for non-owning access. Not used for Lale `ref of T`: say **reference** and **take a reference**. Older frozen records may use it descriptively. See §1.1, §5.4.                                                                                                                   |
| **buffer**                             | Storage for a container's payload, usually separately allocated on the heap; it may instead be static data or a stack-lowered frame slot as described in §2.3.                                                                                                                                             |
| **capture**                            | The step in receiver evaluation that fixes the object or value an operation acts on, before its operands run. See §6.2.                                                                                                                                                                                    |
| **compound receiver**                  | A receiver expression that selects part of a value, such as `arr[i]` or `r.field`; receiver-variable freeze applies to the outer variable and element-level freeze to the selected element. See §6.3.                                                                                                      |
| **copy (deep copy)**                   | An independent duplicate: a fresh descriptor and fresh buffers with recursively copied contents. From a named place, Lale copies by default. See §3, §5.3.                                                                                                                                                 |
| **count-carrying reference**           | An 8-byte reference value pointing at a materialised copy of the target's descriptor (`array of T`, `text`, `binary`); taking one sets the conservative `taken` mark. See §4.2, §5.4.1.                                                                                                                    |
| **descriptor**                         | A fixed-size record in value storage (a variable slot, field, element, or heap payload) holding counters and pointers to payload buffers it owns logically. See §2.2.                                                                                                                                      |
| **destination / target slot**          | The storage location an assignment writes into; the slot is reused on reassignment. See §3.1.                                                                                                                                                                                                              |
| **destructor**                         | Compiler-generated cleanup that recursively releases an owning value's heap-owned buffers at scope exit, overwrite, or program exit; not a user-callable method. See §5.1.                                                                                                                                 |
| **element-level freeze**               | A compile-time rule preventing replacement of an element that owns its own buffer while a reference to that element is live. See §6.3.                                                                                                                                                                     |
| **escape**                             | A reference value outliving the function that created or received it; forbidden by the reference escape rules.                                                                                                                                                                                             |
| **folding**                            | Compile-time evaluation of constant expressions or initialisers into a fixed result or static data; for example, a module-level constant array folded into static storage.                                                                                                                                 |
| **freeze**                             | A compile-time source rule forbidding replacement of a variable, element, or origin during an operation; not a runtime lock. It covers reference freeze (taken freeze), receiver-variable freeze (operation freeze), origin-slot freeze for reference receivers, and element-level freeze. See §5.4, §6.3. |
| **handle (avoid for Lale references)** | Informal synonym for a reference value or reference variable in older records; current documents say **reference**. OS file handles are unrelated. See §1.3.                                                                                                                                               |
| **heap storage**                       | Runtime-allocated storage for container payload buffers and manual `allocate()` memory; freed automatically or by `release`.                                                                                                                                                                               |
| **heap-owned / non-heap**              | Buffer ownership category: heap-owned buffers are freed by the owning value's destructor; non-heap buffers (static storage or a stack-lowered buffer) are not. See §5.1.                                                                                                                                   |
| **internal temporary reference**       | A compiler-managed reference held for the duration of an operation; one possible implementation of by-reference capture for liveness. Not visible as a Lale reference variable. See §5.4.3, §6.3.                                                                                                          |
| **liveness obligation**                | The requirement that the object captured by receiver evaluation stays alive for the whole operation, even if an operand expression releases other references to it. See §6.3.                                                                                                                              |
| **lowering**                           | Translating a higher-level construct or representation into a lower-level form (for example AST to IR, or IR to machine code). In Lale, “stack lowering” places an eligible local array’s payload in a stack frame slot instead of the heap.                                                               |
| **lvalue**                             | A named place with an address: a variable, field, or array element. Copy semantics apply when reading from an lvalue.                                                                                                                                                                                      |
| **move**                               | For heap-owning values: copy the fixed-size descriptor to the destination, then invalidate/clear the source; the heap payload is not copied or freed. For primitives, copy and move are the same bit copy and there is no moved-from state. See §3, §5.3.                                                  |
| **moved-from**                         | The state of a heap-owning variable after ownership has been transferred out; reading it is a compile error and cleanup does not free its buffers.                                                                                                                                                         |
| **mutation target**                    | For a mutation, the captured object on which insertion, overwrite, or removal is performed; it is reached through the receiver and its storage slot is the one changed. See §6.1.                                                                                                                          |
| **non-owning access**                  | Reading or mutating data through a reference without taking ownership or cleanup responsibility; provided by Lale's `ref of T`. See §5.4.                                                                                                                                                                  |
| **operand expression**                 | In a lexicon operation such as `key in recv = value`, the key expression and the value expression evaluated after the receiver. See §6.1.                                                                                                                                                                  |
| **origin**                             | The storage location a reference points at; `registry` in `ref to registry` is the origin variable. See §4.1.                                                                                                                                                                                              |
| **origin storage slot**                | The actual memory slot of the origin variable, holding its descriptor or scalar value. “Origin slot” is the short form.                                                                                                                                                                                    |
| **origin variable**                    | The variable whose storage slot a reference designates; `registry` in `ref to registry`. See §2.1, §4.1.                                                                                                                                                                                                   |
| **origin-slot freeze**                 | Operation-scoped freeze rule (LDP-0005 §2.2.1, rev 38; implemented by the current compiler): for a mutation through a `ref of lexicon` receiver, replacing the owning value at the origin storage slot during operand evaluation is a compile-time error. See §6.3.                                        |
| **owning binding**                     | A variable, field, or element that logically owns payload buffers and is responsible for releasing the heap-owned ones. See §5.1.                                                                                                                                                                          |
| **owning value / owner**               | A value together with the storage slot responsible for freeing its heap-owned buffers exactly once; copying creates a new owner, moving transfers ownership. See §5.1.                                                                                                                                     |
| **payload**                            | The variable-length contents stored behind a container’s descriptor: array elements, text bytes, or lexicon entry records, keys, values, and index table. It is not copied or freed by a move.                                                                                                             |
| **pointer field**                      | A field inside a descriptor that holds the address of a buffer or other storage; distinct from the descriptor itself.                                                                                                                                                                                      |
| **readonly**                           | A capability modifier on `ref` denying writes through the holder; not a runtime bit inside the reference value.                                                                                                                                                                                            |
| **reassignment**                       | Writing a new value into an existing variable's slot, releasing the old value. See §3, §4.4.                                                                                                                                                                                                               |
| **rebinding (reference)**              | Changing which origin a reference variable designates by assigning another reference value; the reference variable's slot stays put. See §4.4.                                                                                                                                                             |
| **receiver**                           | The expression designating the container in an operation such as `key in recv = value`. See §6.1.                                                                                                                                                                                                          |
| **receiver evaluation**                | Evaluating the receiver expression; under receiver-first order it happens before key and value operands. See §6.2.                                                                                                                                                                                         |
| **receiver variable**                  | The variable named by the receiver expression; for a mutation it is frozen from receiver evaluation through completion. See §6.3.                                                                                                                                                                          |
| **receiver-first**                     | The evaluation rule that evaluates the receiver before the key and value operand expressions, regardless of source order. See §6.2.                                                                                                                                                                        |
| **receiver-variable freeze**           | The operation-scoped freeze on reassigning the receiver variable during a mutation, from receiver evaluation through completion; also called operation freeze. See §6.3.                                                                                                                                   |
| **reference / reference value**        | Lale's non-owning typed value (`ref of T`) created by `ref to x`; an 8-byte pointer to a descriptor copy (count-carrying target) or to the origin's storage slot (storage target). See §4.                                                                                                                 |
| **reference freeze (taken freeze)**    | The compile-time freeze caused by taking a count-carrying reference: the origin cannot be grown, shrunk, or reassigned for the rest of the function; storage references do not freeze their origin. See §5.4.1, §6.3.                                                                                      |
| **reference variable**                 | A variable whose value is a reference. Its slot holds the reference value, not the target's payload. See §4.1.                                                                                                                                                                                             |
| **rvalue / temporary**                 | A value with no name of its own, such as a call result or other expression result. Binding or passing an rvalue moves it.                                                                                                                                                                                  |
| **stack storage / frame storage**      | Per-call storage for function-local variables and parameters (and eligible stack-lowered array payloads); each call has a fresh frame. See §2.3.                                                                                                                                                           |
| **static storage / global storage**    | Whole-program storage for module-level variables and constant data, loaded with the program image and living for the whole run. See §2.3.1.                                                                                                                                                                |
| **storage reference**                  | An 8-byte reference value pointing at the origin's storage slot; used for scalars, `pointer`, `type` (struct), `enum`, `T?`, and `lexicon`; does not freeze its origin. See §4.2, §5.4.2.                                                                                                                  |
| **storage slot**                       | The memory location holding a variable's current value. See §2.1.                                                                                                                                                                                                                                          |
| **take a reference**                   | Create a reference value with `ref to x`; for count-carrying targets this sets the conservative `taken` mark. See §4.1, §5.4.                                                                                                                                                                              |
| **taken mark**                         | Compile-time analysis state for a bound count-carrying reference; not stored in the reference value.                                                                                                                                                                                                       |
| **value storage**                      | The variable's own slot for its value or descriptor: a static/global slot, a stack-frame slot, or a compiler-chosen register. See §2.3.                                                                                                                                                                    |
| **variable**                           | A named storage object with a type and a storage slot.                                                                                                                                                                                                                                                     |

## 8. Where the normative rules live

This guide explains wording; these documents define the rules.

| Topic                                                                           | Normative starting point                                                                                                                                                                        |
| ------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Language syntax, types, units, arrays, lexicons, references in the user guide   | [lale.md](lale.md)                                                                                                                                                                              |
| Array ownership, copy/move, references, freeze, views                           | [LDP-0003](proposals/LDP-0003-dynamic-arrays-and-views.md) (superseded); [LDP-0013](proposals/LDP-0013-dynamic-arrays-views-and-general-references.md) (accepted restatement)                   |
| Parameter passing and reference/alias explicitness                              | [LDP-0012](proposals/LDP-0012-parameter-passing-and-alias-explicitness.md); [ARCHITECTURE.md](ARCHITECTURE.md) §5.14d                                                                           |
| `lexicon` semantics, receiver evaluation order, freeze, layout contract         | [LDP-0005](proposals/LDP-0005-lexicon-container.md); [ARCHITECTURE.md](ARCHITECTURE.md) §4.8, §5.31; [lale.md](lale.md)                                                                         |
| Ownership cleanup, destructors, heap/non-heap buffer metadata, moved-from state | [LDP-0013](proposals/LDP-0013-dynamic-arrays-views-and-general-references.md) §3.1.2; [LDP-0005](proposals/LDP-0005-lexicon-container.md) §2, §3.7; [ARCHITECTURE.md](ARCHITECTURE.md) §4.8     |
| Storage locations: static/global, stack frame, heap payload, stack lowering     | [LDP-0013](proposals/LDP-0013-dynamic-arrays-views-and-general-references.md) §2.1.6, §6.1.3; [ARCHITECTURE.md](ARCHITECTURE.md) §4.12, §5.14a; [ABI_SPECIFICATION.md](ABI_SPECIFICATION.md) §2 |
| Compiler internals, semantic analysis, IR, interpreter representation           | [ARCHITECTURE.md](ARCHITECTURE.md)                                                                                                                                                              |
| Runtime ABI and memory layout                                                   | [ABI_SPECIFICATION.md](ABI_SPECIFICATION.md)                                                                                                                                                    |
| IR serialisation and ownership instructions                                     | [IR_SPECIFICATION.md](IR_SPECIFICATION.md); [ARCHITECTURE.md](ARCHITECTURE.md) §4.7                                                                                                             |

If an example or sentence in this document appears to conflict with one of
those sources, treat this document as stale and follow the normative source.

**Maintenance.** Whenever an accepted LDP or specification changes a
fundamental concept covered here — ownership, references, storage, folding, or
receiver/evaluation order — check this guide for stale explanations and update
it alongside the normative change. This guide must not become an independent
source of rules.
