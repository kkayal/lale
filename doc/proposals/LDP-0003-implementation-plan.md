# LDP-0003 Implementation Plan — Dynamic Arrays and Views

**Companion to** `LDP-0003-dynamic-arrays-and-views.md`. This plan orders the
work that proposal describes into implementation phases, each grounded in the
current codebase and in the concrete specification changes of §4.2. It covers
only the **1.0.0** scope: owned dynamic arrays, contiguous rectangular and
jagged forms, resizing, the narrow whole-range reference, the FFI boundary, and
the replacement of the specialised vector/matrix types. The deferred layers are
listed at the end but not sequenced here.

Each phase records the state at the moment it landed. A _Verification_
paragraph's test count and `lale-validate` totals are snapshots of that
increment, not current claims; _Coverage (2026-11-22)_ is also a snapshot. The
authoritative current counts are recorded under the annex's _Current counts_.

**Reviewer guide:** [LDP-0003-reviewer-guide.md](LDP-0003-reviewer-guide.md)
gives an external reviewer the reading order, the normative/tracking split, the
annex decision index, and the commands that reproduce the verification.

## Codebase map

The concrete work touches these locations. They are referenced throughout.

| Area               | File / symbol                                           | Today                                                                                                                  |
| ------------------ | ------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| IR type enum       | `src/ir/types.rs` `enum IrType`                         | `Array { element, size }` is the **fixed-size** array; `Vec2`/`Vec3`/`Vec4` still exist; `Struct { name }`; `Optional` |
| IR type size       | `src/ir/types.rs` `IrType::size_bytes()`                | returns `None` for `Struct`; `Array` = element size × count                                                            |
| Memory layout      | `src/interpreter.rs` `MemoryManager::compute_type_size` | hardcodes every `Struct { .. }` to **64 bytes**                                                                        |
| Complex load/store | `src/interpreter.rs` `v3_store` / `v3_load`             | `Struct`, `Optional`, `Array`, `Vec*` fall through to "not yet migrated"                                               |
| Array detection    | ~10 call sites (see Phase 1)                            | string tests `contains('[')` / `starts_with('[')`                                                                      |
| Grammar            | `src/grammar/lale.pest`                                 | `array_type`, `rank`, `extent_clause` already present; `vector_type` still present                                     |
| Type name builder  | `src/ast/expr_parser.rs` `build_type_name`              | rejects the bracket-prefix `[T]`; does not yet build `array of T`                                                      |

## Implementation status

This table is the current state, not the historical phase log. It is updated
at each phase close so a reviewer does not have to reconstruct status from the
per-phase notes.

| Component                                         | Status                   | Evidence                                                               |
| ------------------------------------------------- | ------------------------ | ---------------------------------------------------------------------- |
| Grammar and type recognition                      | Implemented              | Phase 1; parse and recognition tests                                   |
| Descriptor, ABI layout, ownership provenance      | Implemented              | Phase 2; ABI §3.2, layout tests                                        |
| Value semantics, static storage, jagged lifecycle | Implemented              | Phase 3; copy/move/destroy and leak tests                              |
| References, freeze, `grow` / `shrink`             | Implemented              | Phase 4; freeze and resize tests                                       |
| FFI import boundary                               | Implemented              | Phase 5; F1 conformance rows                                           |
| Vector/matrix operator migration                  | Implemented              | Phase 6; M1 and P1 rows                                                |
| C export (`export C fn`)                          | Structurally implemented | Phase 7; C-side linkage pending AOT (A-7)                              |
| Fill clause                                       | Implemented              | Phase 8; D1 rows                                                       |
| Ownership stress suite                            | Implemented              | Phase 11.15; `ldp0003_ownership_stress_tests`                          |
| Review follow-up                                  | Implemented              | Phase 11; D1–D9 decided and implemented                                |
| Cross-document consistency review                 | Complete                 | 2026-11-27; all findings fixed (see below)                             |
| “Count never changes” stack lowering              | Implemented              | Phase 9; `stack_lowering_tests`; best-effort, never a semantic promise |
| Compiler OOM robustness                           | Implemented              | Phase 10; `compiler_oom_tests`; no cap                                 |
| Cross-backend conformance                         | Pending AOT              | C4-6 / A-6; roadmap §3.2 deliverables 5 and 9                          |

## Guiding order

The proposal's implementation-gaps section (§4.1) fixes a hard dependency order.
It is repeated here because the rest of the plan follows it:

1. The `is_array_type` predicate rewrite and the gated type grammar come
   **first** (Phase 1) — recognition only. Every dynamic-array form stops here
   with "not implemented yet", and the bracketed spellings remain the only
   working array syntax until the switch in Phase 3d.
2. Then the type system and the descriptor / ABI changes (Phase 2), including
   carrying static extents through to IR. That phase closes with the
   **operator/diagnostic rename** (§4.2.14), which is independent of the type
   spelling: `#count of` / `#size of` already work on `array of T` as of 2b-i.
3. Then value semantics, static storage, and the jagged lifecycle (Phase 3),
   including the fill grammar of §4.2.13.
4. Then the **source-language switch** (Phase 3d, §4.2.15): the bracketed type
   spellings are removed once the constructs they express — fill literals,
   `array of text`, `ref` array parameters — have a new-model equivalent.
   Recognition-only Phase 1 deliberately does _not_ remove them.
5. Then the semantic safety checks — root freeze before element-level freeze,
   `grow` / `shrink`, `ref to` / `copy of`, and `readonly` variance after
   `ref of T` is in the predicates (Phase 4).
6. Then the FFI boundary (Phase 5).
7. Then the vector/matrix operator migration (Phase 6).
8. The `C` modifier comes **last** among the source phases (Phase 7).
9. The best-effort **“count never changes” stack lowering** (§6.1.3) followed
   the completed array lifecycle and fill work (Phase 9, implemented). It is an
   optimisation only: a missed case keeps the heap form, and it can never change
   a program's meaning.
10. **(C4-7 addendum)** A compiler-robustness phase (Phase 10): a failed
    compiler allocation must print a clear out-of-memory message and exit with a
    defined status, not abort inside the allocator. It adds no language size
    limit and changes no array rule.
11. **(Review follow-up)** The findings of the three 2026-11-27 reviews were
    scheduled as a separate phase (Phase 11), not as part of the array
    dependency order. Its items were classified **direct** or **decision**; the
    P0 subset (R1, R2, R3a, R4 via [T-056], and the already-tracked T-055,
    T-054, T-045) preceded release sign-off, and decisions D1–D9 were taken and
    implemented on 2026-11-27.

Two further constraints bind the sequence: `grow` / `shrink` must **not** land
before the freeze-tracking pass that makes them reference-safe, and the
array-type predicate rewrite has a **merged-pull-request grep checklist** (a
silent miss there produces wrong compilation, not a loud failure).

## Phase 1 — Array-type recognition and gated type grammar

**Goal.** Make the compiler recognise `array of T` (and the `2D`/`3D` rank
prefix) as an array everywhere, and land the type-level grammar — `ref of T`,
`view of T`, `readonly`, and `inline` — as parse-and-gate forms. This phase is
**recognition only**: no dynamic-array value is lowered to IR, and the bracketed
spellings remain the working array syntax until the source-language switch in
Phase 3d (§4.2.15).

**Current state.** Arrays are recognised by _string shape_: a type string like
`f64[5]` or `i32[3][4]` is tested with `contains('[')` / `starts_with('[')`. The
new spelling has no brackets, so it would be silently treated as a non-array.
The grammar already parses `array of T` (`array_type` rule), but the type-name
builder and every check below still look for brackets.

**Work items.**

- Recognise `array of T` / `ND array of T` everywhere instead of a bare bracket
  test. The string predicate `is_array_type_str` recognises both spellings
  (`contains('[') || contains("array of")`), and the rectangular/jagged split is
  structural via `TypeName::is_rectangular` / `is_jagged` (which consult
  `array_element` / `rank`). Route these call sites through it:
  - `src/ast/expr_parser.rs` `build_type_name` — build `array of T` instead of
    rejecting the bracket-prefix form.
  - `src/ir_gen.rs` `generate_unary_expr` (`#count of`), `compute_type_size`,
    and `type_string_to_ir_type`.
  - `src/semantic_analysis/analyzer.rs` `expr_type_with_context` and
    `visit_unary` (`#count of`).
  - `src/semantic_analysis/type_compatibility.rs` `types_compatible` (two sites:
    the empty-array rule and the dimension comparison).
  - `src/semantic_analysis/type_conversion.rs` `get_type_category`.
  - `src/semantic_analysis/unit_computer.rs` `count_of_unit`.
  - `src/unit_analysis/mod.rs` `check_binary_operand_types_ok`.
- Land the **type-level** grammar that the branch does not yet carry:
  - `ref of T` / `view of T` as `type_name` alternatives, with `readonly` as an
    optional prefix on either. These are parse-and-gate: semantic analysis
    reports "not implemented yet" rather than a syntax error, so a later phase
    turns them on without a syntax migration.
  - `inline` as a **field-only** type modifier in `type_field`
    (`values as inline array of i32 of 3 elements`). It must be rejected in a
    `var`, a parameter, and a return type; the grammar may parse those positions
    and let semantic analysis reject them, or restrict the production to
    `type_field`.
  - Keep the rank token (`2D`, `3D`, …) recognised **only inside** `array_type`;
    there is no separate lexer pass, so outside a type position `2D` still reads
    as `2` then `D`.

  The _value-side_ forms (`ref to x`, `copy of x`, `grow` / `shrink`) are
  **not** in this phase: they land with the reference/resizing work in Phase 4.
  The runtime `size of` operator lands in Phase 2b (§4.2.14).

- Do **not** remove the bracketed type spellings here. They are removed at the
  source-language switch in Phase 3d (§4.2.15). (`arr_index` keeps its indexing
  and array-literal roles, with `[]` the empty literal.)
- Distinguish rectangular (`2D array of T`) from jagged (`array of array of T`)
  in semantic analysis, and reject mismatched initialiser shapes for the
  rank-prefixed rectangular form (§4.2.12).
- State the `of` rule precisely (§4.2.10): `of` appears in **two** contexts —
  the type-constructor family (`array of T`, `ref of T`, `view of T`), where the
  argument is a **type** and chained forms nest right; and the extent clause
  (`of N elements`, `of n bytes`, `of n chars`) and `size of`, where the
  argument is a value or count. The grammar keeps these contexts distinct. (The
  `size of` operator itself lands in Phase 2b.)
- Clean the grammar comment that still points at
  `doc/dynamic_arrays_and_views.md` and `§13.15`; update it to
  `doc/proposals/LDP-0003-dynamic-arrays-and-views.md` and `§4.2.15`.

**Exit criteria.**

- `array of i32` parses and is recognised as an array throughout semantic
  analysis — never collapsed to its element's scalar type. It does **not** reach
  IR in this phase; the dynamic-array descriptor and IR reachability are Phase 2.
- A grep for `contains('[')` / `starts_with('[')` returns only intentional
  matches (the shared predicate plus the retained bracket form).
- The bracketed spellings still parse. They are removed at the switch in
  Phase 3d, not here.
- A rectangular initialiser with inconsistent row lengths is rejected. The
  jagged form is distinguished here but gated until Phase 3, where jagged
  initialiser acceptance (differing row lengths) lands with the jagged
  lifecycle. (A jagged array rejected where a rectangular operand is required is
  a Phase 6 operator check.)
- The type-level forms `ref of T` / `view of T` / `readonly` and `inline` are
  recognised, gated with "not implemented yet", and rejected in invalid positions
  (`inline` outside a `type_field`, `0D`).

## Phase 2 — Type system, descriptor, ABI, and ownership provenance

**Goal.** Replace the fixed-size IR array with the dynamic-array descriptor,
make struct layout real, and introduce the ownership metadata that distinguishes
heap from non-heap storage.

**Current state.** `IrType::Array { element, size }` is a compile-time fixed
size. `IrType::size_bytes()` returns `None` for structs, and
`MemoryManager::compute_type_size` hardcodes every struct to 64 bytes.
`IrType::DynamicArray` and the shared `Module::struct_layout` exist; struct
store/load in the interpreter still uses 8-byte slots rather than the layout
(below).

**Work items.**

- Add the dynamic-array IR type with the §4.2.6 spelling **`array<i32>`** (the
  source's `array of i32` in the IR's parametric convention, matching
  `ptr<T>`). `[N x T]` is retained but now denotes the `inline` field type
  (field-only).
- Fix the descriptor layout per §4.2.3 / §4.2.4:
  - Rank 1: `{ ptr, rank, count, capacity }` — 32 bytes, `ptr` at offset 0,
    `rank` at 8, `count` at 16, `capacity` at 24.
  - Rank `r > 1`: `{ ptr, rank, count_1 … count_r }` — **no capacity**.
  - `inline array of T of n elements`: `n * sizeof(T)` contiguous bytes, aligned
    to `T`, no descriptor.
- Make **aggregate** layout real, not just field sizes: implement field offsets,
  alignment, padding, and struct/array layout for the supported target ABI, and
  share it consistently across the IR, the interpreter, and the FFI
  implementation. Remove the 64-byte hardcode, and make the interpreter's
  struct store/load use `Module::struct_layout` offsets rather than 8-byte
  slots. (The unused `v3_store` / `v3_load` scaffolding was deleted; the live
  path is `MemoryManager`.)
- Add **ownership provenance** for every owning buffer (§3.1.2, §8.1.2): an
  out-of-band marker recording whether a buffer is **heap** (freed by its
  destructor) or **non-heap** (static or otherwise never freed). This is the
  mechanism that lets static payloads survive while recursive destruction frees
  only heap-owned buffers.
- Add the ownership-aware value **primitives** — **clone** (deep copy), **move**,
  and **destroy** — as IR operations for values containing descriptors. A bytewise
  descriptor copy is _not_ an array deep copy; nested owning buffers must be
  copied or moved recursively. These are the runtime operations; the _binding
  rules_ that decide when a value is copied vs moved (and moved-from linearity)
  are Phase 3.
- Enforce read-only descriptor fields (§4.2.16): reject assignment to `ptr`,
  `rank`, `count`/`.elements`, `dimensions`, `capacity` (rank 1), and the
  `text`/`binary` `ptr`/`bytes`/`chars` fields. `private` is not enough, because
  FFI code must still read the address.
- Apply the ABI type-layout table (§4.2.3) and the new dynamic-array ABI section
  (§4.2.4), including: a zero-product shape has a null `ptr` and no payload; a
  rank-1 reference to a descriptorless origin has synthetic `capacity = count`
  and preserves a zero-count origin pointer verbatim; descriptor fields are
  read-only; rank in the descriptor must agree with the static type.
- **Carry static extents through to IR without putting them in the type.** The
  array type is `array of T` / `ND array of T`: **rank is part of the type, the
  count is not** — `array of i32 of 5 elements` and `array of i32` are the _same
  type_ (§2.1.1, §2.1.10, §2.1.12). Extents are declaration/initialiser
  expressions and may be runtime (§2.1.11), so thread the structural `TypeName`
  (its `array_dimensions`) to descriptor construction and to `inline` field
  layout. Do **not** encode extents in the type string that IR sees, and do not
  let type compatibility distinguish extents. `inline` fields map to the retained
  fixed `[N x T]` (field-only). Add tests that `array of i32 of 5 elements` and
  `array of i32` are type-compatible, that the dynamic form maps to
  `IrType::DynamicArray` (element + rank only), and that an `inline` field maps to
  `[N x T]`.

**Exit criteria.**

- The interpreter creates, indexes, and frees rank-1 and rectangular arrays
  through the descriptor; a struct containing a fixed `inline` array has correct
  offsets, alignment, and padding.
- Descriptor-field assignment is a compile error; `cargo build --workspace`
  passes without the 64-byte struct assumption.
- IR serialisation round-trips rank-1, rectangular, and `inline` types
  without loss. Jagged serialisation is deferred to Phase 3: the jagged type is
  gated here and never reaches IR.
- The clone/move/destroy primitives are distinguishable (a deep copy is not a
  descriptor copy), and rank-1 / rectangular values clone, move, and destroy
  through the descriptor. Nested owning values (arrays of `text`/struct, jagged
  nesting) and the binding / moved-from rules are Phase 3.

**Status (2026-11-13).** The type/layout/provenance/primitive work has landed:
`IrType::DynamicArray`, the descriptor sizes, the shared `Module::struct_layout`
used by the interpreter's struct store/load and by FFI, `Storage` provenance on
memory regions (static payloads are never released), and the `Move` and
`Destroy` IR instructions with interpreter handlers. `DeepCopy` remains the
clone primitive. Read-only descriptor fields are enforced for `text` and
`binary`; the array descriptor's own fields (`ptr`, `rank`, `count`,
`capacity`, `.elements`, `.dimensions`) become assignable targets only once
`.elements` / `.dimensions` exist (Phase 2b), so their rejection lands with that
rename. No `ir_gen` binding rules exist yet: the primitives are reachable from
hand-built IR only until Phase 3.

The ABI half is recorded in code and in the specification:
`dynamic_array_descriptor_fields(rank)` is the field table (rank 1:
`ptr`/`rank`/`count`/`capacity`; rank `r > 1`: `ptr`/`rank`/`count_1 … count_r`),
and `ABI_SPECIFICATION.md §2` plus the new `§3.2` carry the layout, the
zero-product null-`ptr` rule, the reference capacity rule, and the rank
agreement rule. The behavioural halves of those rules attach to descriptor
construction (Phase 3) and references (Phase 4). Static extents are already
threaded correctly: the dynamic form reaches IR as rank only, the `inline`
field form consumes its extents as `[N x T]`, and extent clauses do not affect
type compatibility.

### Phase 2b — operator/diagnostic rename (§4.2.14); the syntax flip is Phase 3d

**Why it is split.** Phase 2b originally bundled the operator/diagnostic rename of
§4.2.14 with the atomic removal of the bracketed type spellings. The two halves
do not share a dependency after all: `#count of` and `#size of` operate on
`array of T` values as of 2b-i (measured: `3` and `12` for both `array of i32`
and `i32[3]`). The flip, by contrast, is blocked until Phase 3 capabilities
exist, because six in-repo lines cannot be expressed without them:

| Location                                                        | Construct                      | Needed capability                    |
| --------------------------------------------------------------- | ------------------------------ | ------------------------------------ |
| `examples/complex.lale:73`                                      | `Sample[41] = [fill with …]`   | fill construction (§4.2.13, Phase 3) |
| `tests/runtime/array_bounds_checking_tests.rs:284`              | `i32[1000] = [fill with 0]`    | same                                 |
| `tests/declarations/function_parameters_tests.rs:241`           | `fn mutate(ref arr as i32[3])` | `ref` array parameters (Phase 4)     |
| `tests/declarations/function_parameters_tests.rs:318, 334, 338` | `text[2]` arrays               | element destruction (Phase 3)        |

`examples/complex.lale` is the byte-identical regression fixture, so the flip
cannot land while its only array spelling is bracketed. The flip therefore moves
to **Phase 3d** (after Phase 3). `test_array_ref_mutation_visible` is converted
there into an expected-diagnostic test, because `ref` array parameters are a
Phase 4 feature. Phase 2 completes with the rename. The steps are:

1. **2b-i — runtime first, both spellings accepted.** Implement descriptor-based
   arrays behind `IrType::DynamicArray`: construction from an initialiser,
   indexing with bounds checks, `#count of` / `#size of`, and destruction. The
   bracketed spellings keep working and remain the regression baseline.
   _Exit:_ new-syntax programs construct, index, size, and free rank-1 arrays
   correctly; the existing suite is unchanged and green.

   _Progress and handover._
   - **Done:** the destructor primitive. `Destroy { value, ty }` carries the
     value's IR type; for `DynamicArray` the interpreter reads the descriptor's
     `ptr` field at offset 0, releases it through `release_owned` (so static
     payloads survive), and clears the field so a second destroy is a no-op
     (`destroy_descriptor` in `src/interpreter.rs`). The destructor accepts the
     memory model's representation of a null `ptr` word (a zero integer or
     `null`), which the zero-product shape stores. `Destroy` keeps the descriptor
     pointer live, because the frame reclamation that frees the slot still uses
     it.
   - **Done (increment 1): construction from a literal.** A local or global
     (`var xs as array of i32 = [1, 2, 3]`) now builds the descriptor and a
     compact payload via `initialize_dynamic_array_from_literal` in
     `src/ir_gen.rs`: `__lale_malloc_u64` for `count * sizeof(T)` bytes, each
     element stored at `payload + i * sizeof(T)`, then `ptr@0`, `rank@8`, and the
     count words from `dynamic_array_descriptor_fields(rank)` (rank 1 also
     writes `capacity@24`). A zero-count literal stores a null `ptr` and
     allocates nothing. Rejected with a clear error: the fill form
     `[fill with ...]` (Phase 3 grammar), jagged nesting, element types that own
     heap data (element destruction is Phase 3), and an element whose generated
     type differs from the declared element type.
   - **Done (increment 1): observation.** `#count of` reads the descriptor's
     count word — the product of the per-dimension `count_i` words for a
     rectangular array — and `#size of` returns `count * sizeof(T)`, for an
     identifier (or parenthesised identifier) bound to a dynamic array, local or
     global. Fixed `i32[N]` operands keep their compile-time behaviour.
   - **Done (increment 1): indexing.** A dynamic array is indexed for both read
     and write through `dynamic_array_element_address`, which loads `ptr`
     (offset 0) and, per dimension, that dimension's `count_i` word, emits the
     same 1-based `BoundsCheck` the fixed-array path uses, and computes the
     row-major offset `((i1-1)*c2 + (i2-1))*c3 + ...` scaled by `sizeof(T)`.
     Indexed assignment, compound assignment (`xs[i] += v`), and
     `pointer to xs[i]` share that address; `#type of` and `debug` of an element
     report the element type. Semantic analysis strips the `array of T` spelling
     when computing an element type (for reads and for indexed assignment) and
     requires exactly one index per dimension. Element types that own heap data
     stay rejected at indexing as well as construction.
   - **Done (increment 1): release.** `emit_auto_free` emits
     `Destroy %slot, array<T>` for every dynamic-array local in scope before the
     frame's allocas are freed, and a test case releases its own arrays before
     the case scope is popped. Overwriting a local's descriptor (a `var` inside a
     loop body reuses one slot) destroys the previous payload first, so only the
     zeroed first iteration sees an empty slot. Globals are released at program
     exit by `emit_global_dynamic_array_auto_destroy`, mirroring the global text
     pass (including suite-scope globals); a global descriptor is static storage,
     so only its heap payload is released. `ref` parameters are caller-owned and
     are skipped.
   - **Done (increment 1): by-value parameters and returns (2b-i-3).** A
     descriptor crosses a by-value boundary as a _value_: `Load` of a
     `DynamicArray` materialises its `2 + rank` words as an `array<T>` struct
     value, `Store` writes them back at the ABI offsets, and `deep_copy_value`
     copies the words and duplicates the payload into a fresh buffer (so the
     callee owns an independent copy and mutating an element never reaches the
     caller). The copy derives the live count from the descriptor's `rank` and
     extent words, so it works for every rectangular rank too. By-value array
     parameters join the existing aggregate deep-copy path and the by-value copy
     warning now fires for them; their copies are released with the callee's
     frame. A returned local's payload transfers with no copy — the return site
     clears that slot's `ptr` word, so the frame cleanup is a no-op on that path
     and a sibling branch's local is still released. Returning a global (or
     imported global) materialises a heap copy, because static storage must
     never reach the deallocator and a global is never moved-from (§3.1.2).
     Binding an existing array variable (`var b = a`) deep-copies, and an unused
     call result is released at the end of its statement. `ref` / `copy` array
     parameters stay gated (Phase 4), as are whole-array reassignment, optional
     arrays, array loop variables, array literals passed directly to a
     parameter, and rvalue arrays in `#count of` / `#size of` / indexing /
     interpolation / `debug`.
   - **Temporary non-conformance (recorded, not a design change):** rvalue
     arguments are always deep-copied and the moved-from linear pass is absent.
     §3.1.2 promises that an rvalue argument (a call result, a temporary) _moves_
     into a by-value parameter, so allocation counts stay deterministic (lines
     1052–1053), and that a moved-from source is a compile error until
     reinitialised. Today a call result passed to a parameter is copied and the
     temporary is released after the call, and a returned local is moved out at
     run time without a static moved-from check. Both are Phase 3 work; programs
     are correct, only allocation counts and the missing linear diagnostic differ.
     _Status (Phase 3a, step c):_ the moved-from linear check and the `return` /
     binding moves are implemented; the rvalue-argument move landed with the
     value-semantics completion (see "Still open in 3a" below), so the argument
     allocation count now matches the specification too.
   - **Done (increment 1): the semantic gate.** Rank 1 and every rectangular
     rank are accepted in a variable declaration (local or global), as a
     by-value parameter, and as a return type; the jagged spelling reports Phase
     3, and `ref of` / `view of` stay rejected. Non-`inline` struct fields and
     enum variant fields still report a clear "not implemented yet" error
     instead of reaching code generation. Fields spelled
     `inline array of T of N elements` remain the descriptorless `[N x T]` form
     and are accepted. A rendered type string (`array of T`, `ND array of T`)
     maps back to `IrType::DynamicArray` in `type_string_to_ir_type`, so
     type-string lookups (debug output, imported globals) no longer stop at an
     internal error.
   - **Done (increment 1): rectangular ranks (2b-i-4).** `ND array of T` is a
     `2 + rank`-word descriptor `{ ptr, rank, count_1, ..., count_r }` with no
     `capacity` word (a rectangular array is always compact) and a payload of
     `product(count_i)` element slots in row-major order (ABI §3.2). Construction
     derives the extents from the nested literal (equal extents per depth,
     otherwise a compile error), allocates the product in one block, and writes
     every `count_i` at its `dynamic_array_descriptor_fields(rank)` offset; a
     zero extent in any dimension yields a null `ptr` and no allocation.
     `#count of` and `#size of` multiply the extent words at run time. Indexing
     bounds-checks every dimension against its own live count and accumulates
     the row-major stride, so reads, writes, compound assignment, and
     `pointer to` work for rank 2 and above (rank 3 is covered by tests). The
     descriptor deep copy and the `Destroy` payload release are rank-generic, so
     rectangular locals, globals, parameters, and returns are leak-free.
   - **Done (increment 1): IR round-trip for optional composites.** Optional
     helper structs now take one shared, IR-safe name from `optional_struct_name`
     in `src/ir/types.rs`: the inner IR type rendering is passed through the same
     sanitiser as qualified function names, so `vec3<f64>?` registers
     `%optional_vec3_f64_` instead of an unparseable `%optional_vec3<f64>`, and
     the IR generator and interpreter agree on the struct definition, its field
     layout lookup, and the `optional_` prefix test. `parse_type` accepts a `?`
     suffix after any base type — scalars, `ptr<T>`, vectors, `array<T>`,
     `ND array<T>`, `[N x T]`, and `%Struct` — and `parse_const` reads its type
     through the same parser, so `const vec3<f64> 0` no longer leaks `?` or `<`
     into value-id parsing. An absent optional with a composite payload is built
     with the first-class `none` instruction, because the IR constant set has no
     typed zero for aggregates; this also fixes `var t as text? = nothing` at run
     time.
   - **Done (increment 1): whole-array formatting (LDP-0003 §3.4).** `write`
     and string embedding render a dynamic array as plain bracketed values with
     no type or unit annotations — `[1, 2, 3]`, `[]` for a zero-count rank-1
     array, and `[0]` for a one-element zero array, matching the source
     literals. §3.4 is explicit only for rank 1 and silent on nested rows, so a
     rectangular rank nests brackets exactly as the literal that constructs it
     (`[[1, 2], [3, 4]]`, `[[], []]` for a `2 by 0` shape). `debug` emits the
     §3.4 JSON form — the element type and unit appear once for the whole array,
     with a runtime `dimensions` list and the flat row-major `values`, e.g.
     `{"type": "i32", "unit": "", "dimensions": [3], "values": [1, 2, 3]}`.
     Element rendering reuses the scalar conversions, so an element formats
     exactly as `write element` does (a `char` element is a `u32` in IR and
     renders as its code point, like a scalar char write). Both forms are real
     IR loops — a counter slot, condition/body/exit blocks with a back-edge, and
     an accumulating `text` slot fed by `Concat`, which frees both operands as
     it builds the result — so no interpreter-only logic is involved. The
     accumulator alloca is reclaimed with the frame and the final text is
     consumed by `write`/`debug`, so formatting is leak-free.
   - **Next (after the 2b-ii rename):** the Phase 3 items: element destruction,
     the jagged lifecycle, the fill-literal grammar, value-semantics assignment
     (release-then-copy), the moved-from linear pass, and the rvalue-move
     optimisation above. The 2b-i runtime increments are complete.
   - **Still open beyond this increment (as of 2b-i):** whole-array reassignment
     (`xs = ys`) was rejected at the time; element types that own heap data were
     rejected rather than constructed, indexed, or formatted;
     descriptor-carrying struct and enum fields, and the jagged lifecycle, were
     Phase 3. Whole-array reassignment landed with the Phase 3a value-semantics
     completion; the rest landed in Phases 3a–3c.

2. **2b-ii — operator/diagnostic rename (§4.2.14).** Land the rename against
   both spellings; the bracketed type spellings stay valid.

   **Done (2026-11-15).** `.elements` / `.dimensions` (read-only), the runtime
   `size of` (shallow content bytes for arrays, `text`, and `binary`), and the
   `elements=` bounds vocabulary are live against both spellings. `#count of` and
   `#size of` are gone in-repo (except this plan and the proposal). The text / binary
   and descriptor width words were corrected to store as `u64` (so the load-side
   `int↔uint` normalisation was removed); the typed-store follow-up is `[T-039]`.
   Bracketed type spellings, the fill literal, and the semantic gate are untouched.

**Work items for 2b-ii.**

- `.elements` replaces `#count of`: the total element count, mapping to `count`
  (rank 1) or the product of the `count_i` words (rectangular). It carries
  `<elements>`.
- `.dimensions` returns a rank-1 `array of u64` holding the per-dimension counts,
  in order. It carries `<elements>`.
- `#size of` becomes the runtime `size of`, returning `u64 in <bytes>` with the
  shallow **content** size: `.elements × sizeof(T)` for an array, `.bytes` for
  `text` and `binary` — not the descriptor. It may still be folded when the value
  is known. `#type of` and `#unit of` are unchanged.
- Diagnostics report `elements=5`, replacing `size` in compile-time messages and
  `length` in runtime ones: `array index out of bounds (index=6, elements=5)`.
- `.elements`, `.dimensions`, and the descriptor fields are read-only;
  assignment to them is rejected (§4.2.16).
- Migrate every in-repo use: 21 `#count of` (all in
  `tests/runtime/dynamic_array_tests.rs`) and 22 `#size of` occurrences, plus
  the parser and unit tests that parse the old spelling. The single `#count of`
  on a fixed `i32[2][3]` operand (`dynamic_array_tests.rs:839`) migrates to
  `2D array of i32` here, since rectangular dynamic arrays are implemented.
- Leave the bracketed type spellings, the fill literal, and the semantic gate
  untouched; they belong to Phase 3d.

**Exit criteria for 2b-ii.**

- No `#count of` or `#size of` remains in `src/`, `tests/`, `examples/`,
  `stdlib/`, or documentation (except the proposal and this plan, which record
  the history).
- `.elements` and `.dimensions` work for rank-1 and rectangular dynamic arrays;
  `size of` returns the content size for arrays, `text`, and `binary`; bounds
  diagnostics report `elements=`.
- The workspace builds and every suite passes with the bracketed spellings still
  accepted as the regression baseline.

**Standing reminders for this workstream.**

- Tag the concluding commit `v0.2.0` once the whole proposal is implemented
  (through Phase 7) and the suite is green; that tag marks the array
  implementation. Phase 4a-i records the same gate, which supersedes this
  reminder's original Phase-3d wording.
- `doc/silent_errors_audit.md` was refreshed for the 0.2.0 release boundary
  (version 0.2.0, audit date 2026-11-21; `doc/TODO.md` [T-018] is current), so
  the 0.1.0 reminder is resolved.
- `[T-036]` optional packing: **resolved** — `T?` now uses the AAPCS64 packing
  `{ is_present: bool, value: T }` (payload at `align_up(1, align(T))`), and the
  fixed 16-byte layout is gone (`src/ir/module.rs`, `src/interpreter.rs`,
  `src/ir_gen.rs`).
- `[T-014]` AOT endianness: canonical little-endian is now an obligation of the
  AOT backend (the interpreter materialises no multi-byte value as bytes), and it
  carries the ABI conformance test the item proposes.
- `[T-039]` type-directed stores: the interpreter's `Store` still carries the
  value's type rather than the destination field's, so the load-side `int↔uint`
  normalisation was removed (2b-ii) and the producers were corrected instead.
  The store/verifier enforcement that prevents a future regression is a separate
  `doc/TODO.md` item, not part of Phase 2b.

**Release.** `Cargo.toml` is already at `0.2.0`, and the specifications record
`Snapshot: Lale v0.2.0`. The tag and audit obligations are listed in the
standing reminders above.

## Phase 3 — Value semantics, static storage, and the jagged lifecycle

**Goal.** Make ownership observable, cheap at module load, and correct for
nested (jagged) values.

**Current state.** `text` literals already lower to `ConstString` static data;
arrays and nested values do not. Move semantics for `return` and rvalue binding
are specified (§3.1.2) but not yet uniform. Array rendering (`write` + JSON
`debug`) is already done for rank-1 and rectangular arrays (2b-i); only jagged
rendering remains.

**Why it is split (approved).** The original single-phase scope had two
sequencing conflicts — the static→heap transition depends on Phase 4's
`grow`/`shrink`, and the §4.2.7 documentation bundled Phase 4's reference and
pass-mode material — and it otherwise packed a large amount of independent work
into one increment. Three increments, each independently green:

### Phase 3a — Element ownership, binding, and the fill grammar

**Goal.** Un-gate arrays whose elements own heap data, make copy vs move
observable, and land the fill literal.

_Progress and handover._

- **Done (step a): the fill grammar (§4.2.13).** `[fill N elements with v]`
  states its own count, `[]` is the empty literal, and `[0]` a one-element zero
  array. The refined element-ownership predicate
  (`dynamic_array_element_owns_heap_data` in `src/ir_gen.rs`) is the single gate
  for per-element work: `text`, `binary`, a struct with an owning field, an
  owning optional or vector, and a nested array own heap data; scalars,
  scalar-only structs, and scalar vectors do not.
- **Done (step b): per-element destruction.** `emit_dynamic_array_destroy`
  emits an element loop before the descriptor-level `Destroy` when the element
  type owns heap data, so each element's payload is released and only then the
  element buffer. Every release site routes through it: locals
  (`emit_dynamic_array_auto_destroy`), globals
  (`emit_global_dynamic_array_auto_destroy`), an unused call-result temporary,
  the loop-reuse release at a `var` declaration, and temporary array arguments.
  The loop reads its bound as `i64` (`load_dynamic_array_count_i64`), so a
  descriptor that is still in its zeroed, never-constructed state (the first
  iteration of a loop body) is an empty loop rather than a variant mismatch,
  and a zero count runs zero iterations. A moved-out return slot is cleared
  whole (`emit_dynamic_array_clear_descriptor`: null `ptr`, zero extents), so
  the frame cleanup's loop and `Destroy` are both no-ops on that path. A `text`
  element whose bytes come from a literal carries static provenance, so
  `release_buffer` leaves them alone.
- **Done (step b): per-element deep copy.** `emit_dynamic_array_deep_copy`
  allocates a fresh payload of the same shape and `DeepCopy`s one element at a
  time; the destination descriptor is rebuilt from the source words with the
  new `ptr`. It backs `var a = b`, a by-value parameter of an owning element
  type, and the returned-global materialisation. The zero-product shape stays a
  null `ptr` with no allocation. The word-level `DeepCopy` of a descriptor value
  (`deep_copy_descriptor` in `src/interpreter.rs`) therefore only ever sees
  element types that own nothing, and its documentation records that invariant.
- **Done (step b): construction, indexing, and fill un-gated.** A literal
  element is an rvalue this frame owns, so it is moved into the new buffer;
  one that reads another array's element is copied first. Indexing returns the
  element _value_, which borrows the array's payload for an owning element, so
  every consumer that takes ownership copies: a `var` binding, a store into
  another element, a struct-field assignment, a whole-variable assignment, a
  `return`, and a literal element. An indexed store releases the element it
  overwrites before storing the new value, so repeatedly overwriting an element
  in a loop is leak-free. `[fill N elements with v]` gives each slot its own
  deep copy — a shared seed would alias N slots onto one buffer and be freed N
  times — and evaluates the seed only when the count is non-zero.
- **Done (step b): formatting of owning elements.** A `text` element is copied
  (`copy_text`) before it reaches `Concat`, which frees what it consumes, so
  `write xs` and `"{xs}"` no longer free the array's element data; the debug
  `values` list quotes `text` elements so the JSON stays valid.
- **Done (step b): IR round-trip for descriptor values.** The instructions that
  carry a struct name (`buildstruct`, `extractfield`, `insertfield`, `fieldptr`,
  `getfieldptr`, `unwrapoptional`) accept a composite spelling such as
  `array<%text>`, which the tokenizer splits at `<` and `>`. Without that, every
  owning-element program failed `--roundtrip`.
- **Done (step c): the binding asymmetry (§3.1.2, lines 1043–1053).**
  `var a as array of text = b` and `var a = m[1]` deep-copy (the source keeps
  its buffer), while `var a = f()` moves: the binding stores the descriptor the
  call returned, so there is one allocation and nothing left to release. A
  literal is still constructed directly in the variable. The difference is
  asserted on the generated IR (`tests/ir/ownership_move_tests.rs`): the move
  binding emits neither a `dyncopy` loop nor a second `__lale_malloc_u64`, and
  the copy binding emits both.
- **Done (step c): the `return` move for every owning value type (§3.1.2,
  lines 1017–1027).** A returned _local_ hands its heap buffers to the caller.
  `generate_return` clears the owner at the return site — `emit_ownership_clear`
  writes an empty `text`/`binary` (null pointer, zero lengths) into each owning
  slot, recursively through struct fields, optional payloads, and fixed-array
  elements — so the frame cleanup's free is a no-op on that path only. A returned
  local dynamic array additionally has its whole descriptor cleared (null `ptr`,
  zero extents). Clearing per path matters: a compile-time "this local was
  returned" marker would also skip the free on a sibling path that did not
  return, which leaked a `text` local whenever the other branch fell through
  (`tests/runtime/ownership_tests.rs` covers the sibling and one-sided cases).
  Before this, only `text`/`binary` identifiers were marked, so returning a local
  struct left the caller with a freed `text` field. A returned value that only
  borrows buffers owned elsewhere — an array element, a struct field, or a
  global — is deep-copied instead, because its owner keeps them (only `return a`
  of a named local moves).
- **Done (step c): the moved-from linear check (§3.1.2, lines 1031–1036;
  §8.1.2, "Moved-from detection").** A new pass in `SemanticAnalyzer` tracks
  which function-local variables own heap buffers and which have been moved by
  a `return` on the current linear path. Reading one is a compile error naming
  the move, and so is writing an element or a field of one; assigning the whole
  variable reinitialises it and clears the state. The state is flow-sensitive:
  each branch of `if` / `when` / `match` / `switch` / `loop` is analysed from
  the same entry state, and the join keeps a variable moved-from only when
  every path that can reach the join moved it, so a `return` in one branch
  never poisons a sibling branch or the code after a one-sided construct. A
  parameter is a move source too, because a by-value parameter owns its copy; a
  global is not, because the global binding is never moved-from.
- **Done (value-semantics completion): the three remaining §3.1.2 gaps.**
  Whole-array reassignment is implemented for `a = b` (deep copy), `a = f()`
  (move), and `a = [ ... ]` (construct); the right side is copied or moved
  first, then `a`'s old payload is released (per element when the element type
  owns heap data), then the new descriptor is stored — so `a = a` is safe, and
  the literal shape rules (flat / nested / ragged diagnostics) match a
  declaration. A by-value dynamic-array parameter now **takes ownership** of
  the descriptor it receives: the caller deep-copies an lvalue argument and
  moves an rvalue one (one allocation, no copy), and the callee's frame
  releases it exactly once. An owning rvalue used directly as an expression is
  released at the end of its statement — `size of f()`, `f()[1]`,
  `f().elements` / `f().dimensions`, `write "{f().name}"` — unless a binding,
  return, argument, element/field store, or constructor moves it; a field or
  element read out of such a temporary is deep-copied, so an escaping read
  stays valid. This closes the rvalue-argument temporary non-conformance
  recorded under 2b-i.
- **Done (fill-seed release):** a fresh temporary used as a fill seed is now
  released once after the non-zero-count fill loop, so a seed that owns heap
  data no longer leaks; a zero-count fill still does not evaluate the seed.
- **Resolved (2026-11-22):** the text replaced by `s = xs[1]` when `s` already
  held a value is now released before the new value is stored — `[T-040]`
  closed, pinned by `text_reassignment_releases_the_previous_buffer`.
  `ref` / `copy` parameter modes and `grow` / `shrink` remain Phase 4.
- **Pre-existing, unrelated to this phase:** `write` of a struct value as an
  rvalue (e.g. `write f()` where `f` returns a struct, and therefore
  `write people[1]`) reaches a `generate_output` ICE; `debug` is the supported
  path and is leak-free. This predates the array work and is recorded as
  `[T-041]`.

**Work items.**

- Un-gate `array of text` / `array of struct`: construction, indexing,
  per-element deep copy, and per-element destruction (recursive destroy of each
  owning element).
- Implement the binding asymmetry (§3.1.2): `var a = b` and `var a = m[1]`
  deep-copy, while `var a = f()` moves the rvalue. Implement the `return` move
  and the rvalue-binding move.
- Implement the moved-from linear check (a new semantic pass over assignments
  and returns).
- Land the fill value grammar (§4.2.13): `[fill 10 elements with 0]` states its
  own count; `[]` is the empty literal, `[0]` a one-element zero array.
- Land the value-semantics / type-notation / `.elements` / `.dimensions` / units
  parts of the §4.2.7 `lale.md` updates (partly landed in 2b / 2b-ii).

**Exit criteria.**

- `array of text = ["alice", "bob"]` constructs, indexes, deep-copies, and
  destroys without leak; a mutated copy is isolated from its source.
- `var a = b` deep-copies while `var a = f()` moves; use-after-move is a compile
  error.
- `[fill 10 elements with 0]` constructs a 10-element array and a zero-count fill
  does not evaluate its element expression.

### Phase 3b — Static folding of global arrays

**Goal.** Make module load allocation-free for global array literals.

_Progress and handover._

- **Done: folding to static storage.** A global whose value is a dynamic-array
  literal becomes the IR global's `initializer`: a nested `Constant::Array` of
  `Constant` elements that keeps the source literal's shape (`[[1, 2], [3, 4]]`
  for rank 2), so the printed IR renders a folded global exactly like the literal
  that produced it and `--roundtrip` re-materialises the same value. When the
  interpreter initialises globals it lays that constant out before `main` runs:
  the element payload in a fresh static region, every element recursively, and
  then the descriptor words from `dynamic_array_descriptor_fields(rank)`. A zero
  extent stores a null `ptr` and allocates no payload. `MemoryManager::store_value`
  is the one placement primitive shared with `Instruction::Store`, so a folded
  value is laid out exactly as a value written at run time — including the memory
  model's rule that a struct stores one entry per field while a `text` stores its
  three words (§2.1.6).
- **Done: owning elements fold completely.** A `text` element (or a struct
  field of one, however deeply nested) puts its bytes in their own static region
  through `alloc_static_string`, so `array of text`, `2D array of text`, and
  `array of struct-with-text` fold like scalars. Folded shapes: scalar elements
  (including `char` code points), `text` string literals, struct constructor
  calls folded field by field (nested structs included), `[fill N elements with v]`
  with a constant count and value, every rectangular rank, and `[]`.
- **Done: provenance.** Every folded buffer lives in a `Storage::Static` region,
  so `release_owned` refuses it and each destructive path — the per-element
  destroy loop, `destroy_descriptor`, the program-exit sweep, and a moved copy's
  own cleanup — treats it as non-owning. A copy of a folded global (a binding, a
  by-value argument, a `return`) is a fresh heap copy, so nothing static ever
  reaches the deallocator, and folding a mutable global stays safe because the
  storage is merely _not freed_, not read-only.
- **Superseded: the "not folded" list.** The 1,048,576-element cap was removed
  (H-2), jagged globals fold (Phase 3c and the 6e follow-up), and V-8 rejects a
  non-constant initialiser instead of constructing it at load. Every admitted
  initialiser now folds; the only remaining constant-in-principle exclusions
  are general rather than array-specific (an integer `^` [T-005] and a member
  read rooted at a struct/enum global [T-052]). See _Constant-initialiser folder
  extension (2026-11-22)_.
- **Known gaps.** §2.1.6 requires a _non-constant_ global initialiser to be a
  compile error (`var b as array of i32 = [x, y]`); V-8, later in this plan,
  made it one, and the `static_folding_tests` rejection tests pin the rule.
  Dynamic arrays in a non-root user module were initially unsupported because
  that module's IR did not declare `__lale_malloc_u64`; Phase 4b-2 fixed this by
  generating non-root modules against the merged module and seeding the stdlib
  externs. §2.1.6's "declared without an element initializer" case needed the
  `var` initialiser to become optional; that landed after 4b-2 and is described
  under Phase 4b-2's fixed items.
- **Tests:** `tests/runtime/static_folding_tests.rs` asserts, on the printed IR,
  that a folded global carries its literal initialiser and that the entry point
  contains no `__lale_malloc_u64` call — the direct form of "module load performs
  no allocation" — plus that a moved/returned folded global keeps its value with
  no `HEAP LEAK`, that scalars, floats, `bool`, `char`, rectangular blocks, and
  struct-with-`text` elements all read back, that a fill folds, that a
  non-constant initialiser is rejected (V-8), and that the folded value
  survives `--roundtrip`.

**Work items.**

- Fold global array initialisers to **static storage** — descriptors _and_ every
  payload, including nested buffers and `text`/`binary` bytes — so module load
  performs no allocation (§2.1.6). Extend the `ConstString` treatment to arrays
  and nested values.
- Mark folded buffers `Storage::Static` so recursive destruction skips them, and
  preserve that provenance when the outer value is moved.

**Exit criteria.**

- `var xs as array of text = ["alice", "bob"]` at global scope performs no
  runtime allocation.
- A folded global that is later moved preserves static provenance and is not
  freed.

### Phase 3c — The jagged lifecycle

**Goal.** Make `array of array of T` a first-class value.

_Progress and handover._

- **Done: the type is accepted.** `visit_type_name` no longer rejects the jagged
  spelling. The type maps to a rank-1 `DynamicArray` whose element is itself a
  `DynamicArray`, so it is a different type from the rectangular `2D array of T`
  (one contiguous row-major block) and keeps its own descriptor-per-row layout
  (§2.1.12). Any nesting depth is accepted (`array of array of array of T`, and a
  jagged outer array of rectangular blocks such as `array of 2D array of T`);
  `ref` / `view` wrappers and optional arrays remain gated as before.
- **Done: construction.** A nested literal builds the outer payload as one block
  of inner descriptors. Each nested literal is constructed into a scratch
  descriptor slot by the same `initialize_dynamic_array_from_literal` routine and
  stored into its payload slot, so ownership of the row buffer transfers to the
  outer array. Rows may differ in length; a shape that does not nest at all is a
  semantic error (`… initialiser must be a nested list of rows`), and a
  rectangular literal nested deeper than its rank is now reported at the
  declaration too (it used to surface as a bare IR-generation error).
- **Done: indexing.** `m[i][j]` is one checked address calculation per level:
  `dynamic_array_index_walk` consumes each layer's own rank of indices, emits the
  same 1-based bounds check per dimension (the `index out of bounds` message
  reports `elements=M`), and follows the element address into the next inner
  descriptor. Reads, writes, compound assignment, `pointer to m[i][j]`, and a
  partial index used as an inner-array value (`rows[1]`, `rows[1].elements`,
  `rows[1].dimensions`) all work. An index chain that stops inside a layer, or
  runs past the innermost element, is a semantic error rather than an ICE.
  Assigning a whole sub-array (`rows[1] = other`) stays rejected until Phase 4.
- **Done: copy, move, destroy.** Because `type_owns_heap_data` is true for a
  `DynamicArray` element, the Phase 3a machinery recurses: the destroy loop
  destroys an inner descriptor through its address (not a copied value) and the
  deep-copy loop recurses into the inner array, so no row buffer or nested `text`
  payload is ever aliased. An outer move (`return rows`) clears only the outer
  descriptor, so its inner rows travel with it and the frame cleanup is a no-op.
  The program-exit sweep releases a jagged global recursively.
- **Done: rendering.** `write` / `"{m}"` nest one bracket pair per level,
  exactly as the source literal (`[[1, 2], [3]]`). `debug` states the row type
  once (`"type": "array of i32"`), reports the outer extent in `dimensions`, and
  nests one JSON array per row, quoting ownable element text. §3.4 does not
  describe a jagged shape, so the nesting follows the literal — the same reading
  the rectangular form already uses.
- **Static folding covers jagged globals too.** The `DynamicArray` constant arm and the
  `const_eval` fallback (added with the 6e follow-up, which also repaired a non-root
  module's array-of-`text` and struct-with-array globals) fold a nested literal to a
  static constant, so `@g: array<array<i32>> = [[1, 2], [3]]` is emitted as data and
  module load performs no allocation — §2.1.6 holds for rank-1, rectangular, and
  jagged globals alike.
- **Still open after 3c:** whole-sub-array assignment, growth (`grow` /
  `shrink`), and `ref` / `copy` parameter modes belong to later phases. (The
  jagged static fold is done — see the bullet above.) The rectangular rank
  limits and the fill grammar are unchanged.
- **Tests:** `tests/runtime/jagged_array_tests.rs` covers the ragged literal,
  reads and writes, deep-copy isolation through a binding and a by-value
  parameter, an outer move, empty and mixed-empty shapes, three-level nesting,
  `array of 2D array of i32` blocks, nested `text` elements (recursive copy and
  destroy with no `HEAP LEAK`), `write` / `debug` rendering, bounds traps at both
  levels, a released top-level jagged global, and the rectangular/legacy
  regression. The semantic suite asserts the flat-list and over-nesting
  diagnostics and that ragged rows are accepted for the jagged type.

**Work items.**

- Un-gate the jagged type in `visit_type_name`.
- Implement construction from a ragged nested literal, indexing, copying, moving,
  and recursive destruction of nested arrays. (Resizing the outer array is
  `grow` / `shrink`, deferred to Phase 4.)
- An outer-array move must preserve the ownership metadata of its inner arrays.
- Implement jagged rendering (`write` + JSON `debug`).

**Exit criteria.**

- A jagged initialiser with differing row lengths is accepted (the clause
  deferred from Phase 1).
- A jagged array's outer move preserves its inner arrays' ownership; recursive
  destruction does not double-free or leak.

### Deferred to Phase 4

- The static→heap transition when a resize requires a new buffer (resize is
  Phase 4).
- The `grow` / `shrink` and parameter-passing (`copy` / `ref` / `readonly ref`)
  documentation in §4.2.7.

## Phase 3d — The source-language switch (§4.2.15)

**Goal.** Remove the bracketed type spellings (`i32[5]`, `[i32]`) and the
semantic gate, so that `array of T` / `ND array of T` are the only array type
spellings and reach IR as descriptors.

_Progress and handover._

- **Done: the grammar has one array spelling.** `type_name` no longer accepts a
  bracketed prefix or postfix; `arr_index` remains an expression rule, so `[]` is
  still the empty literal and `[0]` a one-element zero array. `array of T`,
  `ND array of T`, the nested jagged form, and the optional extent clause are the
  array type grammar.
- **Done: every in-repo declaration migrated.** The ~110 bracketed declarations
  in the test suites, `examples/complex.lale`, and the user documentation now use
  `array of T` / `ND array of T`; struct fields use `inline array of T of N`
  where a fixed C layout is wanted. `examples/complex.lale` (line 78) uses
  `of 41 elements filled with Sample(0, 0, 0)` (count 41, unchanged); Phase 8
  replaced the bracketed fill literal, and its stdout is byte-identical plain
  and with `--roundtrip`.
- **Done: the bounds suite follows §2.1.4.** A literal index below 1 is still a
  semantic error (it violates the 1-based rule); a limit against a live extent is
  a runtime abort naming the live count (`index=N, elements=M`), for rank 1 and
  rectangular arrays alike.
- **Done: `ref` array parameters.** `test_array_ref_mutation_visible` became an
  expected-diagnostic test: `ref` / `copy` dynamic-array parameters stay gated
  until Phase 4, so the declaration is rejected rather than silently copied.
- **Done: dead machinery removed.** The bracket fold in
  `type_name_to_ir_type_free`, `TypeInference::extract_array_base` /
  `extract_array_dimensions` and the array-string comparison branch, the
  bracket-string IR constructor (`array_type_string_to_ir_type`), the fixed-array
  parameter and argument copy paths, the fixed-array element assignment and
  compound-assignment branches, `compute_array_offset`, and the semantic
  `extract_dimension_from_type` are gone. `inline array of T of N elements` still
  maps to the fixed `[N x T]` IR type for struct fields, which is the only
  remaining producer of `IrType::Array`.
- **IR spelling.** Confirmed `IR_SPECIFICATION.md`'s `array<T>` (and
  `ND array<T>`) for the dynamic form; a jagged element nests as
  `array<array<i32>>`. The fixed `[N x T]` spelling remains only for an `inline`
  field's byte layout.
- **Remaining:** `ref` / `copy` array parameters and `grow` / `shrink` are
  Phase 4 (`ref` / `copy` mandatory-modifier work); whole-array reassignment
  landed with the Phase 3a value-semantics completion. The LDP-0003 proposal
  records the historic bracketed spellings by design; the standalone rationale
  document has been retired.

**Preconditions.** Phases 3a–3c are complete: the fill grammar (§4.2.13),
element destruction, and the jagged lifecycle exist, so every construct the
bracketed spellings express has a new-model equivalent. The blocker table in
Phase 2b lists the four constructs that force this ordering.

**Work items.**

- Remove both bracketed forms from `type_name`: the `[T]` prefix and the
  `T[N]` / `T[N][M]` postfix. `arr_index` keeps its indexing and array-literal
  roles; `[]` stays the empty literal and `[0]` a one-element zero array.
- Migrate the ~110 bracketed declarations in 17 test files, plus `examples/` and
  the documentation. `i32[10]` becomes `array of i32`, or `array of i32 of 10
elements` where the declared count is load-bearing.
- Rework the bounds suite (`tests/runtime/array_bounds_checking_tests.rs`, 25
  declarations). Compile-time rejections that relied on a bracketed extent become
  runtime aborts, which is what §2.1.4 requires; keep a static check only where a
  declared extent literal is still visible to the analyzer.
- Convert `test_array_ref_mutation_visible`
  (`tests/declarations/function_parameters_tests.rs:241`) into an
  expected-diagnostic test, because `ref` array parameters are Phase 4.
- Delete the semantic gate and any dead machinery, confirm the IR spelling in
  `IR_SPECIFICATION.md`, and re-run `lale-validate`.

**Exit criteria.**

- No bracketed type spelling remains in `src/`, `tests/`, `examples/`, or
  `stdlib/`; the workspace builds and every suite passes.
- `array of T` reaches IR as a dynamic array with no gate in the way.
- `cargo run --bin lale-validate` reports no increase in silent-error counts.

## Phase 4 — Resizing and references (the safety-critical phase)

**Goal.** Land `grow`/`shrink` and the complete reference model together, so the
freeze and escape rules are sound from the start.

**Constraint.** `grow` / `shrink` cannot precede freeze tracking (§4.1), so the
reference and freeze work lands first and the resizing statements follow.

**Why it is split.** The phase covers independently verifiable layers:
(4a) the reference value model and the static freeze rules; (4b-0) optional
dynamic arrays; (4b-1) dynamic-array struct fields; (4b-2) the resizing
statements; and (4c) the specification updates. Within 4a, array references land
first (4a-i), then the inline-field value path (4a-0), then `text` / `binary`
references and the element-level freeze (4a-ii), then the escape and
global-eligibility analyses (4a-iii). Each increment is independently green; they
are **not** each independently safe, and the open points below say exactly which
guarantee a later increment supplies.

The two 4b prerequisites are not optional polish. `grow xs by <value>` may
be given an optional value that evaluates to `nothing` (§2.1.8, Annex B), which
needs `array of T?` to be a usable type — and the same type is the result of
`inverse` in Phase 6. `grow s.items by [x]` and `s.items[1] = v` are 1.0.0
requirements (§2.1.8), which need dynamic-array struct fields; before 4b-1 only
`inline array of T of N elements` fields existed.

> **Do not release between increments.** 4a-i ended with three explicitly
> tracked open points (O1–O3). O1 (escape through a `type`) and O2 (borrowing a
> mutable or exported global) are **closed** by 4a-iii, and O3 (`text` /
> `binary` references) was delivered by 4a-ii. **Phase 4a is complete**; the
> reference model has no known dangling-reference hole. `v0.2.0` still waits for
> the whole proposal (through Phase 7). The full statements are under “Open
> points (4a-i)”.

### Phase 4a-i — Array references and rectangular partial indices

**Goal.** Land `ref of array of T`, `ref to`, `copy of`, and reads through a
reference, with root freeze, for dynamic arrays of every rank.

**Work items.**

- Add the **grammar and AST** for the `ref to x` and `copy of x` expression forms
  (distinguished from the `ref`/`copy` parameter modifiers and the `X of T` type
  family). `grow` / `shrink` are 4b-2.
- Add `IrType::Reference { target }`: a reference value is an 8-byte pointer to a
  materialised **copy** of the target's descriptor (LDP-0003 §3.1.4, "not a
  pointer to the descriptor"). It owns nothing: `Destroy` is a no-op, a shallow
  copy is the whole copy, and `size_bytes` is 8.
- Accept `ref of array of T` / `readonly ref of array of T` in type positions;
  reject `ref of ref of T`, a non-count-carrying source type, a reference return
  type, a reference global, and a reference as an array element type.
- Implement `ref to <lvalue>` (whole arrays), `copy of <ref-or-owning array>`,
  reads through a reference (indexing, `.elements`, `.dimensions`, `.rank`,
  `size of`, rendering, `pointer to`, by-value reference parameters), rebinding
  (`r2 = r1`), and the `readonly` write rejection with its variance rule.
- Implement **rectangular partial indices** as lvalues (LDP-0003 §2.1.7):
  `m[i]` designates the stored row (type `array of T`), `m[i].elements` and
  `m[i].dimensions` read its remaining shape, binding it deep-copies the row, and
  `ref to m[i]` synthesises a rank-1 descriptor over the frozen payload.
- Remove the `ref` / `copy` dynamic-array parameter gate. A by-value `ref of T`
  parameter copies the reference value; a `ref xs as array of T` parameter
  aliases the caller's descriptor (element mutation only, no rebinding or
  resizing); `copy` stays an explicit by-value deep copy.
- Land **root freeze**: while a reference to an array is bound in the function,
  `grow`, `shrink`, and whole-array reassignment of that array (or of its root
  through a subobject) are compile errors. 4b-2 consumes the same mark.

**Exit criteria.**

- `var xs as array of i32 = [1, 2, 3]; var r as ref of array of i32 = ref to xs`
  reads `r[2]`, `r.elements`, and `size of r` without copying; `write r`
  renders the origin.
- `ref to` rejects a literal, a call result, and any rvalue.
- `r[i] = v` writes through a writable reference; the same write through a
  `readonly ref` is a compile error.
- `var row as array of i32 = m[1]` deep-copies a rectangular row; `m[1][2] = v`
  mutates in place; `ref to m[1]` points into `m`'s buffer.
- Reassigning a frozen origin is a compile error.
- `copy of r` produces an independent owned array; `copy of xs` is an explicit
  deep copy.

**Done (4a-i).** `IrType::Reference` (8-byte pointer to a descriptor copy),
`ref to` / `copy of`, reads through a reference, `readonly`, reference
parameters, root freeze, and rectangular partial indices are implemented. Two
defects found in review and fixed:

- An unannotated `var r = ref to xs` inferred a raw `Ptr` type and did not
  freeze `xs`, leaving a dangling reference after `xs = ...`. `ref to` now
  produces a `Reference`-typed value (a pointer reinterpretation) and the freeze
  hook no longer depends on an explicit annotation. Regression tests cover both.
- `ref of ref of T` flattened to one wrapper when rendered, producing a bogus
  type-mismatch diagnostic on top of the restriction. The renderer now keeps
  every wrapper; a test asserts the declared type is spelled in full.

**Open points (4a-i).** These are tracked open items, not acceptable
limitations. O1, O1b, and O2 were **safety holes** now closed by 4a-iii; O3 was a
**gated feature** delivered by 4a-ii; N1 and N2 are documented behaviours that are
**not** open points, recorded here so they are not mistaken for defects.

| #   | Open point                                                              | State                                  | Closed by |
| --- | ----------------------------------------------------------------------- | -------------------------------------- | --------- |
| O1  | Returning / globally storing a struct or enum that contains a reference | **Closed — 4a-iii**                    | 4a-iii    |
| O1b | Storing a reference-carrying value in a shared test-suite variable      | **Closed — 4a-iii**                    | 4a-iii    |
| O2  | Borrowing a global that is mutated elsewhere or is exported / imported  | **Closed — 4a-iii**                    | 4a-iii    |
| O3  | `ref of text` / `ref of binary`, and the element-level freeze           | **Closed — 4a-ii-1**                   | 4a-ii     |
| N1  | Unparenthesised `copy of ref to xs` does not parse                      | Not an open point — parser ergonomics  | n/a       |
| N2  | A partial index of an rvalue is materialised and read as a value copy   | Not an open point — intended semantics | n/a       |

**O1 — reference escape through a `type` (closed by 4a-iii).** The escape check
was per-function and only rejected a reference _type_ in a return or global
position. It was **not transitive through `type` fields**, so a value that
contains a reference could escape. This was accepted before 4a-iii:

```lale
type Holder
    r as ref of array of i32
end type

fn make(xs as array of i32) returns Holder
    return Holder(ref to xs)
end fn
```

`xs` is the callee's by-value copy (or a `ref of` parameter), so `Holder.r`
points at storage reclaimed when `make` returns: a dangling reference and a
use-after-free hazard. The proposal requires the check to be transitive (§3.1.4,
“The check is transitive through `type` values”), so 4a-iii adds a
`type contains a reference` predicate over struct fields and enum variants and
rejects returning or globally storing any value of such a type. This also covers
“a reference received as a parameter” through a wrapper type.

**Closed (4a-iii).** `SemanticAnalyzer::reference_path_in_type` walks a rendered
type through optional payloads, dynamic-array elements, fixed-array and vector
spellings, and named `type` / enum-variant fields (cycle-guarded), returning the
field path that carries the reference. The predicate is applied at four
boundaries: the return type of every function, a global `var`, a global
`unsafe decl`, and a write into a global. The write check asks the symbol
database whether the target resolves to a global
(`SqliteSymbolManager::is_variable_global`), so a local that shadows a global is
unaffected. The direct `ref of T` messages are unchanged; the transitive form
names the path, for example “a value of type 'Holder' that carries a reference
(at 'Holder.r') cannot be returned”. The array-element restriction (§2.1.9) uses
the same predicate, so `array of Holder` and an `inline` array of a
`ref`-carrying type are rejected too, and its diagnostic now states that the
rule is transitive. Sixteen regression tests cover the struct, nested-struct,
optional, recursive, enum-variant, parameter-origin, global-declaration,
`unsafe decl`, assignment, suite-variable, array-element, global-shadowing, and
accepted-local cases; three more cover the pointer escape rule in suite
storage.

**O1b — storing a reference-carrying value in a test-suite variable (closed by
4a-iii).** A `test suite` may declare `var` and `fn` before its first
`test case`; suite variables are shared by every case and outlive each case, so
a value stored in one escapes exactly like a global. This was accepted before
4a-iii:

```lale
type Holder
    r as ref of array of i32
end type

test suite S
    var holder as Holder? = nothing

    test case escape
        var xs as array of i32 = [1, 2, 3]
        holder = Holder(ref to xs)
        assert true
    end test case
end test suite
```

The rule is the proposal's, not an addition to it. LDP-0003 §3.1.4 now states
that inside a suite the suite scope plays the role of the global scope
(`lale.md` § Testing), so “stored in a global” covers suite-level storage;
each suite is also an isolated namespace, so no other suite can reach such a
value. `SqliteSymbolManager::shared_storage_of` reports a name as
`SharedStorage::Global` or `SharedStorage::Suite` (resolving the nearest scope
through the database), and the four boundaries reject a reference-carrying
value in either. The same resolver now backs the raw-pointer escape rule
(`Cannot assign pointer to local variable …`), which previously consulted only
the module-global table and therefore missed suite variables. A suite variable
of an ordinary type (`var counter as i32 = 0`) is unaffected, and a local
inside a case shadows the suite variable as before.

**O2 — borrowing a mutable or shared global (closed by 4a-iii).** `ref to g` for
a global was accepted unconditionally. The proposal permits a global origin only
when the global is **module-private** (not exported or imported) and **provably
never resized or replaced**, including nested sub-objects; the proof is a
**whole-module mutation analysis** (§8.1.2). Both an exported global and a
module-private global reassigned in another function were accepted before 4a-iii:

```lale
var g as array of i32 = [1, 2, 3]
fn mutate() returns nothing
    g = [7, 8, 9]
end fn
fn check() returns nothing
    var r as ref of array of i32 = ref to g
    mutate()
    write r[2]          // reads the stale descriptor: g's old payload was released
end fn
```

The per-function root freeze in `check` sees `ref to g`, but it cannot see
`mutate`'s assignment, so no error is reported. This is exactly the
cross-function case the proposal says the per-function freeze cannot handle.
4a-iii closes it with a whole-module scan: every write into long-lived storage is
recorded as a path (`SharedMutation`), every `ref to` into it is recorded as a
pending borrow (`SharedBorrow`), and `check_shared_storage_borrows` runs at the
end of the module's visit. Three conditions must hold: internal linkage, no
exposure (`is_shared`), and no recorded write at or above the borrowed path. The
path rule is documented with its table in `ARCHITECTURE.md §4.5.5`, “Borrowing
Long-Lived Storage”. Suite storage is covered with the same machinery, keyed by
`SharedStorageId::Suite(name)`.

**Hook for 4b-2.** `grow` / `shrink` are invalidating writes too. When 4b-2 lands,
each of them must call `SemanticAnalyzer::record_shared_mutation` with its target
path; otherwise a borrow can survive a resize performed in another function.

**O3 — `text` / `binary` references and element-level freeze (gated feature).**
`ref of text` and `ref of binary` were rejected during 4a-i with an explicit
“not implemented yet (Phase 4a-ii)” diagnostic, so no program could create such
a reference. 4a-ii-1 lifted the gate and implemented reads / `write` /
`size of` / `copy of` / parameters through the copied descriptor; 4a-ii-2 added
the **element-level freeze**: reassigning an owning element or field (a `text`,
`binary`, nested array, or `inline` field) while a reference into it is live is
a compile error. **Closed by 4a-ii.**

**N1 — unparenthesised `copy of ref to xs` (not an open point).** The expression
parser treats `copy of` and `ref to` as prefix operators, and a prefix operator
consumes an ordinary operand rather than another prefix operator. So
`copy of ref to xs` stops at the second `ref` with a grammar error. This is an
ergonomics limit, not a semantic gap; both workarounds are supported and tested:

```lale
var c as array of i32 = copy of (ref to xs)   // parenthesised
```

```lale
var r as ref of array of i32 = ref to xs
var c as array of i32 = copy of r              // the spelling the proposal uses
```

Making prefix operators recursive (`pointer to value at p` has the same
restriction) is a separate parser change; nothing normative is missing because
the proposal’s examples pass a reference _value_ to `copy of`.

**N2 — a partial index of an rvalue (not an open point).** `m[i]` on a
rectangular array is an lvalue designating the stored row, and **reading** it as
a value deep-copies the row (§2.1.7). For `make()[1]` the base is a temporary, so
the compiler materialises the temporary’s descriptor and deep-copies the row
into a fresh owned array; `var row = make()[1]` is therefore a correct read and
leaks nothing. The forms that need a stable location are rejected:
`make()[1][2] = v` is a **grammar error** (assignment targets are identifier
paths plus indices), and `ref to make()[1]` is a **semantic error**
(“`ref to` requires an addressable stored value”). No action is pending here.

**Release impact.** 4a-i is **not** a release boundary. O1, O1b, and O2 are
closed (see above), and O3 landed in 4a-ii, so **Phase 4a is complete**: the
reference model has no known dangling-reference hole. Do not cut the `v0.2.0`
release until the whole proposal (through Phase 7) is implemented; 4b and later
phases remain.

**Verification (4a-i).** 3593 nextest tests pass (3555 baseline + 38 new);
build, fmt, and clippy are clean; `examples/complex.lale` is byte-identical plain
and `--roundtrip` (`76dfd17c…a30b`); `lale-validate` is unchanged at
`0 HIGH / 11 MEDIUM / 151 LOW (162)`.

### Phase 4a-0 — Inline-field value path (prerequisite for 4a-ii)

**Goal.** Make `inline array of T of N elements` fields usable as values:
construct, read, index, write, copy, and pass by value. The byte layout exists
from Phase 2, but the value path was never wired up; today even
`write s.values[2]` reaches an internal compiler error, and no fixture exercises
the form. 4a-ii's `ref to s.values` cannot be built without this.

**Work items.**

- Add a fixed-array value representation to the interpreter (`Value::Array`), so
  an inline field's elements live inside the struct value and are independent of
  any frame slot. The IR type stays the existing `[N x T]`.
- Make struct construction, store, and load **type-aware for `Array` fields**:
  `BuildStruct` loads the argument's elements into the value; `store_value`
  writes them element-wise at the field's inline offset; and `load_complex_mem`
  reconstructs them. Extend `deep_copy_value` and `destroy_value` accordingly.
- Add the `Ptr(Array)` → `Array` identity conversion at the constructor call (an
  `Array` value is pointer-like), so passing an array literal to an inline field
  no longer ICEs.
- For a stored struct, read an inline field as a **field pointer**
  (`StructFieldPtr`) so indexing and writes use the existing fixed-array pointer
  path; an rvalue struct reads the field value, with a fixed-array element
  extraction for indexing.

**Exit criteria.**

- `var s as Sample = Sample(1.0, [1, 2, 3])` constructs.
- `s.values[2]` reads the element; `s.values[2] = 9` writes it in place.
- `var t as Sample = s` copies the struct, and mutating `t.values` does not
  change `s.values`; passing `s` to a function preserves the inline bytes.
- No `HEAP LEAK`; `examples/complex.lale` is byte-identical.
- `.elements`, `write s.values`, and `ref to s.values` remain 4a-ii (they need
  the synthesised descriptor).

**Done (4a-0).** Inline `array` fields are real values. `Value::Array` carries
the elements in row-major order; `BuildStruct`, `store_value`, and
`load_complex_mem` are type-aware for `Array` fields, so the bytes are written
element-wise at the field's inline offset. `Ptr([N x T]) → [N x T]` is an
identity conversion, a stored field reads as a typed field pointer, and an
in-register field indexes through the new `ExtractArrayElement` instruction.
`debug` and string embedding render the elements. Element assignment
(`s.values[i] = v`) writes in place. The deferred array views (`.elements`,
`.dimensions`, `write`, `size of`, `ref to`, `copy of`, passing as an array) and
a **whole-field assignment** (`s.values = ...`) produce one clear Phase 4a-ii
diagnostic instead of an ICE, a runtime error, or a leak. `#type of s.values`
still reports the symbol spelling `array of i32`; 4a-ii will report
`ref of array of i32` once inline reads are references.

`#unit of <member access>` now resolves the field's declared unit instead of
hitting the identifier-only ICE, closing a pre-existing defect.

Four review fixes kept the silent-error baseline flat: `get_field_ptr_typed`,
`ExtractArrayElement`, and the two member-access type-name helpers were written
without `unwrap_or`/`unwrap_or_else`, which would each have added a LOW
`Silent unwrap_or` finding. The first sub-agent pass landed at 164; the
baseline is restored to 162.

**Verification (4a-0).** 3614 nextest tests pass (3593 baseline + 21 new);
build, fmt, and clippy are clean; `examples/complex.lale` is byte-identical plain
and `--roundtrip` (`76dfd17c…a30b`); `lale-validate` is
`0 HIGH / 11 MEDIUM / 151 LOW (162)` — flat.

### Phase 4a-ii — Text / binary references, element-level freeze, inline views

**Goal.** Complete the reference model for `text` / `binary`, freeze the
sub-objects a reference can reach, and lift 4a-0's inline-field array-view gate.

**Why it is split.** Three independently verifiable layers: (ii-1) the
text/binary reference value and its read paths; (ii-2) the path-based
element-level freeze; (ii-3) the inline-field descriptor and its array view.
Each lands green; ii-2 uses ii-1's text/binary references, and ii-3 uses 4a-0's
typed field pointer.

#### Phase 4a-ii-1 — Text / binary references

**Work items.**

- Accept `ref of text` / `ref of binary` and `readonly` on them. The reference
  value is an 8-byte pointer to a copy of the 24-byte `text` / 16-byte `binary`
  descriptor; reads load the target value from it.
- Implement `ref to` for a stored `text` / `binary` variable, field, and array
  element.
- Make the read paths work through a reference: `.ptr` / `.bytes` / `.chars`,
  `write`, `size of`, `copy of`, interpolation, concatenation, `debug`, equality,
  and by-value `ref of text` / `ref of binary` parameters.
- Apply the variance rule (writable → `readonly`, never the reverse) and keep
  text ↔ reference conversions explicit (`copy of`).

**Exit criteria.**

- `ref to s` (text), `ref to s.name`, and `ref to xs[i]` on an `array of text`
  read, measure, copy, and render correctly; none frees the origin.
- `copy of r` is independent; `write r` and `size of r` work; `r` passes to a
  `ref of text` / `readonly ref of text` parameter.
- `ref of text` from a non-text source, and implicit text ↔ reference
  conversions, are compile errors.

**Done (4a-ii-1).** Text and binary references are live. The value is an 8-byte
pointer to a copy of the target's descriptor (24-byte `text`, 16-byte `binary`);
`ref to` accepts a stored variable, struct field, or array element; reads
(`.ptr` / `.bytes` / `.chars`, `write`, `size of`, `copy of`, interpolation, `~`,
`debug`, equality) and by-value `ref of text` / `readonly ref of text`
parameters work. Reference type mismatches now carry an accurate “no implicit
conversion; use `ref to` / `copy of`” hint instead of the impossible
`x as ref of T` cast. `copy of <text>` is registered as a statement temporary,
fixing its pre-existing unbound-copy leak. Known remaining hole: the
element-level freeze (4a-ii-2) — `p.name = ...` or `xs[i] = ...` after
`ref to p.name` / `ref to xs[i]` is accepted today and leaves the reference
stale (verified: stale read, runtime error, heap leak).

**Verification (4a-ii-1).** 3631 nextest tests pass (3614 baseline + 17 new);
build, fmt, and clippy are clean; `examples/complex.lale` is byte-identical plain
and `--roundtrip`; `lale-validate` is `0 HIGH / 11 MEDIUM / 151 LOW (162)` —
flat.

#### Phase 4a-ii-2 — Element-level freeze

**Work items.**

- Track frozen **paths**, not just roots: the root plus a field/index chain.
  Constant indices compare; a runtime index conservatively matches any element of
  that root.
- Binding a reference to a sub-object freezes **reassignment of that sub-object**
  in addition to the root's whole-variable reassignment (4a-i). Element writes
  _through_ the reference stay allowed.
- Cover the §3.1.4 cases: `ref to s.name` freezes `s.name`; `ref to xs[i]`
  (text / binary / nested array) freezes `xs[i]`; `ref to rows[1]` freezes
  `rows[1]`; `ref to s.values` (inline) freezes `s.values`. Reassigning the whole
  root remains an error.
- Reject **replacing an owned-buffer element through a writable reference**
  (`r[1] = "new"` for a `ref of array of text`), per the §3.1.5 operation
  matrix; scalar element writes (`r[1] = 9`) stay allowed.
- For `text` / `binary`, reassignment is the invalidating event.

**Exit criteria.**

- All six freeze cases are compile errors, including reassigning a field of a
  local struct, an owning array element, a jagged row, and an inline field.
- Element writes through the reference (`r[1] = v`, `s.values[i] = v`) remain
  accepted.

**Done (4a-ii-2).** Frozen **paths** are tracked per function (root + field names

- optional constant indices); a runtime index matches conservatively. A bound
  `ref to <sub-object>` freezes reassignment of that sub-object and of the whole
  root, while a write strictly inside the referenced object stays allowed. All
  §3.1.4 cases are covered: `p.name = ...`, `xs[i] = ...` (text / binary / nested
  `rows[1] = row` (the Phase-4 gate still reports first; the mark is
  recorded for 4b-2), and `s.values = ...`. §3.1.5's owned-buffer rule rejects
  replacing a `text` / `binary` / nested-array element or field through a writable
  reference or a `ref` parameter; scalar element/field writes remain allowed.

Two review fixes closed cross-function holes the first pass missed:

- a `ref` struct parameter could replace an owning field (`p.name = "bob"`),
  freeing a buffer the caller's reference still named (verified stale read +
  leak); owned-buffer field replacement is now rejected, scalar fields stay
  writable;
- a `ref` parameter could rebind the caller's `text` or owning struct
  (`s = "new"`, `p = Person(...)`), invalidating the caller's reference
  (verified stale read + leak). Rebinding a `ref` parameter of an owning type is
  now rejected; a scalar `ref` parameter keeps its inout semantics.

**Verification (4a-ii-2).** 3651 nextest tests pass (3631 baseline + 20 new);
build, fmt, and clippy are clean; `examples/complex.lale` is byte-identical plain
and `--roundtrip`; `lale-validate` is `0 HIGH / 11 MEDIUM / 151 LOW (162)` —
flat.

#### Phase 4a-ii-3 — Inline array views

**Work items.**

- Synthesise a descriptor over the inline bytes for any inline rank:
  `{ ptr = field address, rank = N, counts = declared extents }` (rank 1 also
  `capacity = count`).
- Type an inline field read as `ref of ND array of T`; `.elements`,
  `.dimensions`, `write`, `size of`, `copy of`, passing it as an array (via
  `copy of` to an owning parameter), and `ref to s.values` use the descriptor.
- Implement whole-field assignment (`s.values = other`): copy the value's
  elements into the inline bytes, shape-checked against the declared extents.
- Remove the 4a-0 gates.

**Exit criteria.**

- `ref to s.values`, `s.values.elements`, `write s.values`,
  `size of s.values`, `copy of s.values`, and `s.values = ...` work;
  `#type of s.values` reports `ref of array of T`; none leaks.

**Done (4a-ii-3).** An inline field read is now a `ref of ND array of T` view
synthesised over the field's own bytes: `ptr` = the field address, `rank` = the
declared rank, `count_i` = the declared extents (rank 1 also `capacity`).
`.elements`, `.dimensions`, `write`, `size of`, `copy of`, interpolation,
`debug`, `ref to s.values`, and a `ref` array parameter all consume that view;
element writes go into the inline bytes. Whole-field assignment
(`s.values = ...`) evaluates the RHS once, checks its element count against the
declared extents before writing (a literal mismatch is a compile error; a
runtime mismatch aborts before the field is modified), copies the elements in
place, and releases the temporary. Passing `s.values` to an owning array
parameter is a compile error (use `copy of`).

Two bonus fixes from review:

- A `ref` array parameter now requires the exact rank and element type; a
  `ref of 2D array` view passed to a rank-1 `ref` parameter previously read
  `count_1` as the count (wrong sum, no diagnostic).
- A `ref` parameter called with an rvalue or `copy of` array argument leaked the
  materialised descriptor's payload (pre-existing, reproducible without inline
  fields); the caller now registers it as a statement temporary.

**Verification (4a-ii-3).** 3666 nextest tests pass (3651 baseline + 15 new);
build, fmt, and clippy are clean; `examples/complex.lale` is byte-identical plain
and `--roundtrip`; `lale-validate` is `0 HIGH / 11 MEDIUM / 151 LOW (162)` —
flat. **Phase 4a-ii is complete.**

**Phase 4a-ii exit criteria.**

- `ref to s`, `ref to xs[i]`, `ref to rows[1]`, `ref to s.name`, and
  `ref to s.values` (inline) all read and render correctly; none frees the
  origin.
- Reassigning a frozen `text` / `binary` origin or an owning element/field is a
  compile error.

### Phase 4a-iii — Escape checks and global-origin eligibility

**Goal.** Enforce the 1.0.0 invariant that a reference never escapes the
function that creates or receives it.

**Work items.**

- Reject returning a reference or a type containing one (transitively through
  struct fields and enum variants), including a reference received as a
  parameter and an FFI-origin reference.
- Reject storing a reference, or a type containing one, in long-lived storage:
  a global, or a `test suite` variable shared by every case (O1b — a suite
  substitutes its scope for the global scope, so the same rule covers it).
- Implement global-reference eligibility as a separate **whole-module**
  analysis: a reference to a global is permitted only when the global is
  module-private (not exported or imported) and provably never resized or
  replaced, including nested sub-objects (§8.1.2). The analysis scans every
  mutation site in the module; per-function freeze cannot replace it.

**Exit criteria.**

- All four escape cases are rejected, including references reached through
  fields or nested elements.
- A module-private constant-shape global may be borrowed; an exported,
  imported, or mutated global may not.

**Done (4a-iii).** Reference escape through a `type` is closed (O1, O1b) and so
is the whole-module borrow rule for long-lived storage (O2). The transitive
predicate and the four boundaries are described under “O1” above, suite storage
is covered by the same rule under “O1b” (LDP-0003 §3.1.4 defines the suite scope
as the suite's global scope), and the three-condition borrow check is described
under “O2”. The array-element rule (§2.1.9) was corrected at the same time: it
now rejects a `ref`-carrying element type transitively and says so in the
diagnostic. The same pass also closes the `Holder(ref to xs)` freeze gap: the
freeze walk now descends into constructor arguments, so a reference carried
inside a `type` value freezes its origin exactly like a direct binding.
Verification: 3706 nextest tests pass (3666 baseline + 40 new); build, fmt, and
clippy are clean; `examples/complex.lale` is byte-identical plain and
`--roundtrip` (`76dfd17c…a30b`); `lale-validate` is unchanged at
`0 HIGH / 11 MEDIUM / 151 LOW (162)`. Phase 4a is complete; next is 4b-0.

### Phase 4b-0 — Optional dynamic arrays

**Goal.** Make `array of T?` a usable type. It is required by 4b-2 (`grow xs by
<value>` where the value evaluates to `nothing` skips the grow, §2.1.8 / Annex B)
and by Phase 6 (`inverse` returns the optional form of a rank-2 array and yields
`nothing` when singular).

**Current state.** `visit_type_name` rejects `array of T?` with “optional dynamic
arrays … not implemented yet”. The IR groundwork exists: `T?` uses the AAPCS64
packing `{ is_present, value }` ([T-036] resolved), `none` / `unwrapoptional`
handle composite payloads, optional helper names are sanitised for `array<T>`,
and ownership cleanup already recurses through optional payloads.

**Work items.**

- Lift the gate in `visit_type_name`. Accept `array of T?` (and optional
  rectangular / jagged arrays) wherever an owning array is accepted: local and
  global declarations, by-value parameters, returns, and — with 4b-1 — struct
  fields.
- Construction: `nothing` and auto-wrapping of an owning array; `has value` /
  `has no value`; `value of` on a present optional yields the array (§5.17).
- Copy / move / destroy: a deep copy of a present payload, a move that transfers
  the descriptor, and destruction that frees only the payload.
- `==` / `!=` with `nothing` for optional arrays. Landed 2026-11-24 with the
  C3-2 ratification; it applies to every `T?`, not only arrays.
- IR serialisation: `optional<array<T>>` values survive `--roundtrip`.
- Global initialisers: `nothing` folds; a present literal folds when the static
  folder already supports it, otherwise it stays on the runtime path. Test and
  record which.
- Keep `ref of array of T?` and `array of ref of T` rejected.
- Do **not** implement the grow skip here: it belongs to 4b-2's evaluation order.

**Exit criteria.**

- `fn try_read(n as u64) returns array of i32?` compiles and can return `nothing`
  or a present array; `has value` / `value of` work on the result.
- A copy of a present optional array is independent; destroying the copy does not
  free the original (leak-detector clean).
- `optional<array<i32>>` survives `--roundtrip`.
- `lale-validate` does not increase.

**Done (4b-0).** Optional dynamic arrays are live. Three pieces landed beyond
the original bullet list:

- **The `?` binding rule.** The grammar previously let the element type consume
  the marker, so `array of i32?` parsed as _array of optional `i32`_ and the
  array itself was not optional. `array_type` now wraps a new
  `array_type_core`, and an element type cannot take a trailing `?`; the marker
  therefore always applies to the outermost array (`array of i32?` = optional
  array, `array of array of i32?` = optional outer array). Optional array
  _elements_ are not expressible in 1.0.0; nothing requires them.
- **Value paths.** The literal, return, assignment, and binding paths build the
  descriptor at the inner array type and wrap it. Binding from stored storage
  (`var b = a`, `value of a`, `var xs = value of a`) deep-copies, so value
  semantics hold; an owned rvalue moves. Reassignment releases the previous
  payload after the new value is ready, and `a = nothing` clears it.
- **`nothing` assignment.** `s = nothing` was rejected for _every_ optional,
  not just arrays (the RHS renders as `unknown`). Assignment now accepts
  `nothing` into any `T?` target, which the language already allowed in a `var`
  initialiser.

Destruction covers locals, suite/global storage, and the interpreter's
descriptor destructor, which now also accepts a descriptor stored as an
aggregate value (an optional payload keeps the in-register `array<T>` struct
rather than four separate words). `ref of array of T?` is rejected with a
source-type diagnostic, since an absent optional has no descriptor to point at.

Verification: 3715 nextest tests pass (3706 baseline + 9 new: 6 runtime, 3
semantic); build, fmt, and clippy are clean; `examples/complex.lale` is
byte-identical plain and `--roundtrip` (`76dfd17c…a30b`); `lale-validate` is
**161** (`0 HIGH / 11 MEDIUM / 150 LOW`), one LOW lower than before because the
rank parse now reports a malformed rank instead of falling back to 1.
**Next: 4b-1 (dynamic-array struct fields).**

### Phase 4b-1 — Dynamic-array struct fields

**Goal.** Let a `type` field be an owning dynamic array, so
§2.1.8's field mutation targets exist (`grow s.items by [x]`, `s.items[1] = v`,
`ref to s.items`). Enum variant fields remain gated until the enum payload slot
can hold a descriptor (see the Work items note).

**State before this increment.** `visit_type_def` rejected non-`inline` dynamic-array fields with
“dynamic array struct fields (only `inline array of T of N elements` fields are
supported)”. Only the descriptorless `[N x T]` form existed.

**Work items.**

- Lift the gate for `type` fields. `array of T`,
  `ND array of T`, `array of array of T`, and (with 4b-0) `array of T?` become
  descriptor values inside the aggregate. **Enum variant fields stay gated**:
  an enum value lives in one fixed-size slot whose payload is still laid out as
  eight-byte words, so a descriptor does not fit; even a `text` variant payload
  fails on that slot today. They need a tagged-union layout, tracked as
  [T-044] and scheduled for a later phase (decided 2026-11-17); that work also
  fixes the existing `text` variant payload failure.
- Layout: place the descriptor (rank 1: four words `{ptr, rank, count, capacity}`;
  rectangular: `2 + rank` words; jagged: a rank-1 descriptor whose element is a
  descriptor) at its field offset with correct alignment and padding. Extend
  `Module::type_size_inner` / `type_align_inner` and the ABI layout tests.
- Construction: `Bag([1, 2, 3])` moves the array value into the field; a literal
  element is constructed in place.
- Access: read as a value (a binding deep-copies, §3.1.1), element read/write
  (`s.items[1]`, `s.items[1] = v`), whole-field assignment (`s.items = ...`), and
  `ref to s.items` (a reference into the field's descriptor; the O2 path already
  records field paths).
- Copy / move / destroy: recursive through the field; a moved-from struct must
  not free the moved array; overwriting a field releases the old buffer first.
- By-value parameters and returns for a struct containing an array field.
- IR serialisation: a `%Struct` with an `array<T>` field survives `--roundtrip`.
- Keep `inline array of T of N elements` as the fixed `[N x T]` form; the two
  spellings stay distinct (§2.1.9).
- Decide and test the global case: a folded global struct with an array field
  either folds to static storage or is rejected by the existing
  global-initialiser rule (§5.29).

**Exit criteria.**

- `type Bag` with an `array of i32` field constructs, reads, writes, copies, and
  destroys with no leak; `ref to bag.items` works.
- A struct with an `array of text` field is leak-free on copy/destroy and
  survives `--roundtrip`.
- `s.items = [...]` is rejected while a reference into it is live;
  `s.items[1] = v` is allowed.
- ABI layout tests cover the field's offset and alignment for rank 1 and rank 2.

**Done (4b-1).** A `type` field may own a dynamic array. What landed:

- **Semantic gate.** `visit_type_def` no longer rejects a non-`inline`,
  non-`reference` array field. The enum-variant gate stays with a message that
  names the reason (see the enum note under Work items; the tagged-union layout
  is [T-044]).
- **Layout.** `Module::type_size_inner` / `type_align_inner` already gave a
  `DynamicArray` its descriptor size (rank 1: four words; rectangular:
  `2 + rank`) and 8-byte alignment; unit tests now cover a rank-1 field with a
  trailing byte field and the rank-2 / rank-3 sizes.
- **Construction and values.** An array literal in a dynamic-array context (a
  constructor argument, a call argument, or a return) builds its descriptor
  through `initialize_dynamic_array_from_literal`; the generic
  `generate_array_literal` never receives a dynamic hint. The stale “an array
  literal cannot be passed directly to a parameter” gate was removed.
- **Field access is value-based.** A field read yields the descriptor value and
  `dynamic_array_operand_storage` materialises it in a slot that owns nothing
  (its `ptr` still addresses the field's payload). Element reads and writes,
  `.elements` / `.dimensions`, `size of`, `write`, and `ref to` therefore reach
  the origin. A field of a _nested_ struct is read the same way. (The interpreter
  originally stored an aggregate-typed field as one memory entry; ordinary struct
  fields are now flattened at their ABI offsets, so the read is a value as a
  matter of form, not of layout. See annex C4-8.)
- **Whole-field assignment** (`s.items = [...]`, `s.items = nothing`) rebuilds
  the containing struct with `InsertField` and stores it back, releasing the old
  payload first. The rebuild is layout-independent, so it stays correct now that
  an ordinary struct-typed field is addressable.
- **Copies, parameters, returns, destruction.** A struct copy uses
  `emit_owned_value_copy`, which recurses through descriptor fields with the
  existing per-element copy (a word-level `DeepCopy` would alias an owning
  element type such as `text`). By-value parameters and returns use the same
  helper. A returned local's struct value is rebuilt with its owned leaves
  cleared (`clear_register_value`), so the epilogue destructor is a no-op.
  Local and global storage is destroyed by `emit_owned_value_destroy`, which
  reads aggregate fields as values and destroys descriptor payloads through the
  existing address-based destructors.
- **Globals.** A global struct with an array field is initialised by its
  top-level constructor statement (as other struct globals already are), and its
  payload is released at program exit. The IR is not folded to static storage
  because the constructor is not a constant expression.
- **Freeze.** `b.items = ...` is rejected while a reference to the field is
  live; `b.items[1] = v` is allowed, because an element write changes the
  payload in place.

Known limits recorded for the next increments:

- An enum variant field of array type was gated until the enum payload slot
  could hold a descriptor. [T-044] landed the tagged-union layout (byte-sized
  slot, payload read through the active variant), so an `array of T` variant
  field is accepted and works end to end.
- A three-segment assignment target (`o.inner.items[1] = v`) is rejected by
  semantic analysis; two-segment field targets are implemented.
- A `grow` / `shrink` of a struct field needs the same rebuild path as
  whole-field assignment, and lands in 4b-2.

Verification: 3729 nextest tests (3716 before 4b-1 + 13 new: 9 runtime, 2
semantic, 2 layout); build, fmt, and clippy clean; `examples/complex.lale` is
byte-identical plain and `--roundtrip` (`76dfd17c…a30b`); `lale-validate` is
**161** (`0 HIGH / 11 MEDIUM / 150 LOW`), unchanged.
**Next: 4b-2 (`grow` / `shrink`).**

### Phase 4b-2 — `grow` / `shrink`

**Goal.** Land the resizing statements against the now-sound freeze model, with
optional values (4b-0) and field targets (4b-1) available.

**Work items.**

- **Grammar and AST.** `grow <target> by <value>`, `grow <target> by <extent>
elements filled with <value>`, `shrink <target> by <n>`, and the
  `dimension <d> of` forms of both. A growth value carries its own count; a
  uniform fill states the extent before `elements`. (Phase 8 removed the
  explicit-count form `by <n> = <value>`.) Attach comments and spans like every
  other statement.
- **Target forms.** A variable, a jagged row (`rows[1]`), a struct field
  (`s.items`, `bag.rows[1]`), and nested chains. A rectangular partial index
  (`m[2]`) is an lvalue designating the stored row, not an owning binding
  (§2.1.7), so resizing it is rejected; resize the whole array with
  `grow dimension d of m`. An indexed target
  designates the **stored** element, never a temporary read (§8.1.2).
  `rows[1] = other` (whole-sub-array assignment) lands here too, on the same
  target machinery.
- **Extent and value.** In the uniform clause the extent is `u64 in <elements>`;
  a literal infers that type and unit from the `elements` context; there is no
  implicit conversion (`grow xs by (n as u64) elements filled with 0`), and a
  negative literal is a type error. There is no amount-without-value form:
  `grow xs by 3` is an error. `grow xs by []` and a runtime extent of `0` are
  no-ops; in the uniform clause the fill value is not evaluated.
- **Rank-1 ordinary grow.** The value supplies the new elements and, in the
  value form, its own count (`grow xs by [7, 8]`); a uniform fill states the
  count in the clause (`grow xs by 3 elements filled with 0`). That leaves no
  count to mismatch: removing the explicit-count form also removed the
  count-mismatch error class. A value that evaluates to `nothing` skips the grow
  (4b-0). Capacity grows amortised; survivors **move** without running
  destructors; the old buffer is released after the transfer.
- **Rectangular grow / shrink.** `d` is a compile-time constant in `1..rank`;
  rank 1 keeps `grow m by <value>` / `grow m by k elements filled with v`. For a
  dimension growth the value is a rank-`r` block whose extent along `d` is the
  added extent and whose extent along every other dimension equals the array's
  current extent there; the `k == 1` singleton may be written as a
  rank-`(r-1)` slice. A statically known shape mismatch is a compile error;
  otherwise a mismatch between the value's shape and the current extents is a
  runtime failure. Survivors move to their corresponding row-major indices,
  removed elements are destructed once, and the buffer is rebuilt compact
  (rectangular arrays have no spare capacity). A new shape with a zero extent
  has `ptr == null` and no payload.
- **Zero-extent rules.** If the added slice has zero element slots because
  another extent is zero, change the shape only: do not evaluate or shape-check
  a uniform clause's value (a value-form array is already evaluated, because its
  shape _is_ the amount), allocate nothing, and copy/destruct nothing. A zero →
  non-empty resize requires a value or a uniform fill; a runtime shape mismatch
  is a failure before any modification.
- **Normative evaluation order** (§2.1.8). Value form: evaluate the value once;
  `nothing` skips the grow; an empty value is a no-op; otherwise allocate and
  commit last. Uniform clause: evaluate the extent once; a runtime zero is a
  no-op and the value is not evaluated; otherwise evaluate the value once and
  replicate it; allocate and commit last. A rectangular resize follows the same
  shape, with the added extent taken from the value's shape or from the clause.
  A failure leaves the target unchanged (never corrupted); side effects of
  evaluating the extent or value are not undone.
- **Failure handling.** Allocation failure is fatal; a partially completed deep
  copy cleans up before the abort; survivors and removed elements are moved and
  destructed exactly once.
- **Storage transition.** A resize of a folded global moves its payload to heap
  provenance; recursive destruction frees only heap-owned buffers. A resize of an
  imported global updates the exporter's descriptor (shared by reference,
  §2.1.6).
- **Rejections.** `grow` / `shrink` through a `ref of` value, a `ref` parameter,
  or a `readonly ref`; a frozen root or frozen path (reuse
  `check_frozen_path_write`); a binding that does not own its buffer.
- **Borrow check hook.** Call `record_shared_mutation` for every resize target
  (including indexed elements and struct fields), so the O2 whole-module check
  sees it. Without this, a borrow can survive a resize performed in another
  function.
- **Diagnostics.** Extent type/unit, a statically zero fill extent (there is no
  element to fill), an extent check that names the dimension and extent, a shape
  mismatch that names the expected and actual extents, and the failure messages.

**Exit criteria.**

- Z3.01–Z3.13 pass, including the shape-only zero-extent cases and the exact
  evaluation counts.
- Z3.14 (`nothing` value) passes — enabled by 4b-0.
- Z3.16 (value evaluated once), Z3.17 (partial-copy cleanup), and Z3.18
  (survivor move with resource-owning elements) pass under the leak detector.
  Z3.15 / Z3.15w no longer exist: the explicit-count form was removed, so a
  runtime count mismatch is not expressible.
- A `grow`/`shrink`/reassignment of any borrowed path is rejected, including a
  write performed in another function.
- `grow s.items by [1, 2]` and an indexed target such as `m[i]` work (4b-1), and
  an allocation failure leaves the target unchanged and leaks nothing.

**Done (4b-2).** `grow` / `shrink` are live for rank-1 arrays, jagged rows,
struct fields (including nested field rows), and selected rectangular
dimensions. What landed:

- **Grammar, AST, builder, visitor, printer, exit paths.** `grow <target> by n =
init`, `shrink <target> by n`, and the `dimension d of` forms, with comments
  and spans. (Phase 8 later replaced the growth spelling; the Work items above
  state the final surface.)
- **Semantic checks.** Dimension range, `u64 in <elements>` extent (explicit
  widening, unit, no negative literal), the rank-1 vs `dimension` split,
  literal shape checks, and the singleton-slice form for `k == 1`
  (including a non-literal rank-`(r-1)` value). Rejections: `ref` /
  `readonly ref` / `ref of` targets, frozen paths, `inline` fields, rectangular
  views, and resize targets in another function (the O2 hook).
- **IR.** A new `FailUnless { condition, parts }` instruction renders the
  shape/allocation diagnostics; the interpreter returns an error for a
  non-bool/int/uint condition instead of treating it as false. Rank-1 growth
  reuses spare capacity and doubles otherwise; rectangular resizing always
  rebuilds a compact block. Survivors move without destructors, dropped elements
  are destructed once, and zero-extent changes are shape-only.
- **Whole-sub-array assignment.** `rows[1] = row` deep-copies an lvalue RHS,
  moves a literal/rvalue, releases the replaced inner array, and is safe for
  `rows[1] = rows[1]`. Rectangular partial-index assignment remains a rejected
  view write.
- **Globals.** A module global or a global struct field transitions from folded
  static storage to heap storage and is freed at exit. The root epilogue is the
  single program-end cleanup: it also covers globals merged from non-root
  modules, whose own synthetic `main` is not merged.

Verification: **3805 nextest tests** (3729 before 4b-2, 76 new across runtime,
semantics, tooling, and modules); `cargo build --workspace`, `cargo fmt --all
--check`, `cargo clippy --workspace -- -D warnings`, and `cargo test
--workspace --doc` are clean; `examples/complex.lale` is byte-identical plain
and `--roundtrip` (`76dfd17c…a30b`); `lale-validate` is **161**
(`0 HIGH / 11 MEDIUM / 150 LOW`), unchanged.

**Previously open, now fixed:**

- **Imported-global cleanup.** A non-root module's synthetic `main`
  (which carries its global cleanup) is not merged into the root, so resizing or
  reassigning an imported global used to leak the replacement heap payload. The
  root epilogue now also walks every merged module global (excluding `Import`
  placeholders and deduplicating by `GlobalId`), making it the single
  program-end cleanup. Covered by two module tests: an imported `array of i32`
  resized/reassigned without a leak (also under `--roundtrip`), and an imported
  scalar `text` assigned a heap buffer without a leak.
- **Non-root module IR generation lacked the prelude.** A non-root module
  is now generated against the merged module as its base, with the stdlib
  externs added only when absent (`include_stdlib = false`), so an
  `array of text` or a struct-with-array global no longer fails with
  `ir_type_size: struct 'text' layout unavailable` or a missing
  `__lale_malloc_u64`. Global constant folding gained a
  `DynamicArray` element arm and a `const_eval` fallback, and the interpreter's
  static initialisation is now the single `init_value_at` path (the dead
  `init_constant` / `init_static_dynamic_array` helpers were removed). Covered by
  the imported `array of text` and imported struct-with-array tests.
- **An imported scalar `text` global's initial value was empty on first read.**
  `eval_const` folds a literal-only string to `ConstValue::Text`, and
  `const_value_to_constant` materialises `Constant::String` **only** for a
  `text` / `binary` destination — an optional `text` keeps the runtime store path,
  because a bare string has no optional single-slot constant spelling. Covered by
  `test_imported_text_global_reads_its_initial_value`.
- **Module-graph panic on split `use` statements.** Several `use`
  statements naming one module pushed duplicate dependency edges, which inflated
  the topological sort's in-degree and reported a phantom cycle
  (`No cycles (already checked)`). Both `discover_module` and
  `ModuleGraph::add_module` now deduplicate. Covered by
  `test_separate_use_statements_for_a_global_and_a_function` and the unit test
  `test_topological_sort_with_duplicate_dependencies`.
- **Array source properties.** `.rank`, `.ptr`, and `.capacity` now resolve in
  both the analyzer and IR generation (LDP-0003 §2.1.3): `.rank` folds to the
  static rank, `.ptr` reads the descriptor's first word for every rank, and
  `.capacity` reads the rank-1 capacity word. `.capacity` is **rank-1 only** —
  a rectangular array is always compact, so the property is reported as
  undefined there rather than silently returning the element count. `.capacity`
  carries the `<elements>` unit like `.elements`. All five array properties are
  read-only, and `.ptr` on a non-array still reaches the `text` / `binary`
  field and an ordinary struct field. Covered by
  `rank_ptr_and_capacity_report_the_descriptor`,
  `capacity_follows_the_rank_one_invariants`,
  `rank_ptr_and_capacity_on_synthesised_descriptors`, and four rejection tests.
- **Compound assignment to a whole sub-array.** Rejected: `rows[1] += …` and
  `a += b` on a whole array report a semantic error naming the alternative (a
  loop, `grow`, `copy of`), while element-level compound assignment still works.
  Whole-array binary operators are **not** rejected: Phase 6a implemented the
  element-wise operations of §3.7, and a follow-up (C3-3, 2026-11-24) withdrew
  `/` between arrays in favour of `⊘`. The current set is `+`, `-`, `%`, and
  `⊘`, with scalar `*` and the matrix product kept separate. `~` (append)
  remains rejected. Covered by `test_array_append_rejected`,
  `test_array_compound_assignment_rejected`,
  `test_subarray_compound_assignment_rejected`, and
  `test_element_compound_assignment_remains_valid`.
- **`unsafe decl` with an extent clause.** `visit_unsafe_decl` now requires a
  complete extent clause for a dynamic array (stating the count and matching the
  rank) and `try_generate_unsafe_decl` builds the descriptor and payload, leaving
  the elements uninitialised — which is what `unsafe decl` requests. A
  function-local extent may be a runtime expression, so
  `unsafe decl xs as array of i32 of n elements` allocates `n` slots and starts
  `capacity` at the count. Module-level storage is static data, so only a
  zero-product shape is accepted there (D3). Covered by
  `unsafe_decl_reserves_storage_from_an_extent_clause`,
  `unsafe_decl_accepts_a_runtime_extent`,
  `module_level_unsafe_decl_zero_product_is_static`, and four rejection tests.
- **A zero-product declaration without an initialiser.** The grammar made the
  `var` initialiser optional, `VarDefStmt::value` became `Option<Expr>`, and a
  valueless declaration takes its own semantic path and IR path: the extent
  clause states the whole value, so a module-level declaration emits the
  descriptor as static data (§2.1.6) and a function-local one builds it when it
  executes. Accepted only for a zero-product shape with constant extents;
  every other declaration still needs a value, and the diagnostic points at
  `unsafe decl` when uninitialised storage is what the programmer wants.
  A static descriptor is spelled as a **named-field `Constant::Struct`**, which
  is what makes `0 by 5` expressible — `Constant::Array` cannot carry an extent
  with no rows to nest — and it needs no change to the serialisation format.
  Covered by `zero_product_declaration_without_initialiser` (plain and
  `--roundtrip`) and six rejection/acceptance tests.
- **Z3.17 (partial-copy cleanup under an artificial allocation cap).** Three
  pieces: an allocation-failure hook (`lale run --alloc-fail-at N`, hidden from
  `--help`), checked allocation at every constructor site (array literal, `fill`,
  `.dimensions`, and the deep-copy loop — previously all of them stored a null
  `payload` and carried on), and a **cleanup chain** through the copy recursion.
  A copy records `(payload, elements-stored-so-far, element type)` for each
  enclosing frame; when an allocation fails inside an element's copy, the failure
  block destroys the elements already stored and frees the payload — innermost
  frame first, which can never double-free because an element is stored in its
  parent only after its own copy has succeeded. The same chain covers the literal
  constructor, whose element count is static. Since the runtime aborts by killing
  the process, the residual heap is reported from `write_error_and_abort` under
  injection (frame slots excluded: abandoned frames are not a program leak), so
  the test can compare the residual of a failed copy against its own first
  allocation. Covered by
  `nested_copy_releases_a_partial_copy_under_an_allocation_cap`, which sweeps
  the cap over all six allocations of a nested `array of array of text` and
  asserts that a failed literal leaves nothing behind and a failed copy leaves
  exactly the source's residual — a mutation check (dropping the chain) raises
  the residual from 7 to 8.

**Resolved after 4b-2:** allocation-failure injection used to cover
`__lale_malloc_u64` only. Allocations the interpreter made on its own behalf —
notably inside a `DeepCopy` instruction, which is how a scalar-element array's
buffer and a `text` element's bytes are copied — were invisible to
`--alloc-fail-at`, and those paths had no compiled failure check or cleanup. A-2
closed this: the cap is shared by `__lale_malloc_u64` and the interpreter's copy
allocations, and every nesting level allocates through a checked site with a
cleanup chain.

### Phase 4c — Documentation

**Goal.** Apply the §4.2.7 remainder: `grow` / `shrink`, the reference forms,
parameter passing (`copy` / `ref` / `readonly ref`), the escape rule, optional
dynamic arrays (`array of T?`), and dynamic-array struct fields.

**Exit criteria.**

- `doc/lale.md` documents the reference model, resizing, and parameter passing.
- The documentation matches the implemented diagnostics.

**Done (4c).** `doc/lale.md` gained four sections: **Resizing with `grow` and
`shrink`** (the rank-1 and `dimension d` forms, the `u64 in <elements>` amount,
the fill clause's own count — there is no separate amount to disagree with,
`by 0` as a no-op, `nothing` skipping the grow, a
failed resize leaving the target untouched, and the owning-binding rule),
**References to Arrays** (`ref of T` / `readonly ref of T`, `ref to` a stored
value only, `copy of`, reads and writes through a reference, rebinding, one-way
variance, the descriptor-copy rationale for freezing, the escape rule, and
`text` / `binary`), **References as Parameters** (the three passing shapes in a
table, replacing the stale "a read-only reference is not yet available"
paragraph), **Optional arrays** under Optional Types, and **Fields Holding
Arrays** under Types (including `inline` fields, which were previously
undocumented). The Operators table no longer advertises array append, and
arithmetic now states that a dynamic array has no operator.

Every prose claim was checked against the compiler: each example in the new
sections was compiled and run, and each quoted diagnostic was reproduced. That
check found two defects, both fixed here:

- **`ir_type_to_source_spelling` had no `Optional` arm**, so an optional array's
  source spelling collapsed to the short name `array?`. Any consumer that parsed
  the spelling back — `grow` with a _stored_ optional initialiser
  (`grow xs by 3 = more`) — then failed with "Unknown type 'array'". The arm now
  recurses, which also repairs optional vectors (`vec3<f64>?`).
- **A `grow` initialiser was reported as an unchecked optional.** The warning for
  `T?` variables never tested with `has value` did not recognise that a `grow`
  initialiser consumes the optional (an absent value skips the grow), so the
  idiomatic spelling produced a spurious warning. `visit_grow` now records the
  initialiser as an optional check.

Covered by `grow_accepts_a_stored_optional_initialiser` and
`test_no_warn_grow_optional_initialiser`.

### Deferred to later versions

Ranged views (2.0.0), recoverable allocation failure (`may fail`), and flexible
inline fields stay out of Phase 4 (§6.2).

## Phase 5 — The FFI boundary (imported signatures)

**Goal.** Implement the C→Lale direction — imported signatures and return
handling — without depending on the `export C fn` work scheduled for Phase 7.

**Status (2026-11-18): Phase 5 complete (5a–5e landed).**

- **Done (5a): the declaration form and one resolution.** `signature_return`
  accepts an optional `copy` before the type and an `ffi_extent_clause` after it;
  `FnSignatureStmt` carries `is_copy_return`, `return_extents`, and
  `return_extent_word`. `resolve_ffi_return` (`src/ffi.rs`) is the single
  resolution used by semantic analysis and IR generation: it enforces one
  ownership mode, the array-inside-the-type / `text`-`binary`-after-the-type
  extent placement, the extent count against the rank, the noun (`elements` /
  `chars` / `bytes`), and that every extent is a bare `u64` parameter of the
  declaration. The contract types live in `src/ir/ffi.rs`; the analyzer
  re-exports them, so the two layers cannot drift.
- **Done (5a): the contract reaches code generation and survives IR.**
  `ExternFunc` carries `ffi_return: Option<FfiReturnSpec>`; an imported signature
  that binds a buffer materialises an extern declaration, printed as a trailing
  `[copy array 1 0]` / `[readonly ref text 1]` and read back by the IR parser.
  Contract-free externs keep their historical spelling (calls resolve by name,
  no declaration is added), so the existing IR is byte-identical. A non-root
  module's contracted externs survive `copy_module_to_target`; contract-free
  externs stay implicit.
- **Done (5a): the semantic gate.** A valid `ref` / `readonly ref` / `copy`
  array / `text` / `binary` return is accepted; a plain array return is rejected
  with an ownership message; the markers on a non-imported `fn signature` are
  rejected. Calling a contracted import is rejected with a Phase 5b message, so
  the bare pointer can never be consumed as if it were a descriptor before the
  call-site code exists. Foreign parameters stay as declared (no array
  parameter; the caller passes `.ptr` and `.elements` explicitly).
- **Done (5b): call-site materialisation.** A call to a contracted import emits
  the foreign call for a bare pointer and then builds the Lale value
  (`materialize_ffi_return` in `src/ir_gen.rs`): the descriptor words are the
  pointer, the declared rank, and the runtime values of the extent arguments the
  declaration names (rank 1's `capacity` equals its count). `copy` deep-copies
  the buffer (per element when the element type owns heap data); `ref` /
  `readonly ref` stores the descriptor in a frame slot and yields a reference to
  that copy, so the payload stays the library's. `text` additionally needs its
  byte length: `__lale_text_scan_bytes` (a new runtime hook, documented in
  `ABI_SPECIFICATION.md`) counts `chars` code points and verifies the terminator;
  `chars == 0` reads no byte. The interim call gate from 5a is gone.
- **Done (5c): the two zero rules and the null contract.** Every shape rejects
  `(NULL, n > 0)` with a runtime contract error before any dereference. A
  rectangular zero-product descriptor holds a null `ptr`: a stray non-null
  return is dropped, never freed, and never a crash (F1.03). A rank-1 zero-count
  `ref` preserves the origin pointer verbatim (F1.01, F1.07), which is what lets
  the program release it with the library's deallocator. A zero-product `copy`
  instead selects a null `ptr` (the copy owns nothing and must not adopt the
  library's buffer). `text` with `chars == 0` builds an empty descriptor and
  reads no terminator.
- **Done (5d): the FFI unit rule.** A mismatch against a **declared** unit is
  an error for imported and Lale functions alike (unchanged). A unit-carrying
  value (`xs.elements` in `<elements>`, `text.bytes` / `binary.bytes` in
  `<bytes>`, `t.chars` in `<chars>`) passed to a **unitless foreign** parameter
  now warns, naming the argument, its unit, and the declaration fix
  (`count as u64 in <elements>`); declaring the unit turns the case into a
  checked error. `binary.bytes` now carries `<bytes>` in `UnitComputer` (it was
  unitless); `text.bytes` already did. Passing an array where two foreign
  parameters are declared stays an arity error, with no hidden expansion.
- **Done (5e): the boundary is documented and the F1 rows are pinned.**
  `doc/lale.md` gains "Returning Arrays, Text, and Binary from C" (ownership
  modes, extent binding, zero rules, text trust, units, no marshalling); the
  `text`-interop paragraph now names the real alternatives (the builtin
  `__lale_construct_text_in_place(ptr, bytes)` for a known byte length, the
  `text(ptr, bytes, chars)` constructor for a known code-point count, or an FFI
  return contract). `ARCHITECTURE.md` §4.8 documents the implementation
  (declaration, one resolver, contract on the extern, IR suffix, call-site
  materialisation, zero rules, text hook, unit rule). `ABI_SPECIFICATION.md` §4
  documents the boundary table and zero rules, §3.2 scopes pointer preservation
  to rank-1 references, and the new §6 records F1.01–F1.07 with their
  interpreter coverage. The module merge now also copies any extern a merged
  function calls, so the compiler-emitted text hook keeps its declaration in the
  root module.

**Work items.**

- Add the import **return-type ownership grammar** (§4.2.11): an optional `ref` /
  `copy` / `readonly ref` before the type in an `import fn signature` return,
  followed by the extent clause. A `copy` return is valid only on an imported
  declaration; reject it on a defined function.
- Implement the two-layer boundary of §4.2.5: Lale's descriptor is one layer, the
  declared foreign signature is the other, and there is **no marshalling layer**.
  The programmer passes each foreign parameter explicitly (`c_sum(xs.ptr,
xs.elements)`), and passing the array in place of both parameters is an arity
  error.
- Implement the FFI unit rule: a mismatch against a **declared** unit is an
  error; a unit-carrying value (`xs.elements` in `<elements>`) passed to a
  **unitless** foreign parameter warns, with the fix being to declare the unit
  in the import signature (§4.2.5).
- Implement the FFI return forms: `returns ref of array of i32 of n elements`,
  `returns copy …`, `returns readonly ref …`, and the `text`/`binary` analogues
  (`of n bytes` / `of n chars`). Rectangular returns name each extent
  (`returns ref of 2D array of f64 of rows by cols elements`).
- Enforce the two **distinct** zero rules (§4.2.4, §4.2.5): a zero-count rank-1
  reference to descriptorless storage **preserves the origin pointer verbatim**,
  whereas a zero-product rectangular result **must have a null pointer** and the
  foreign function must return null and leave no allocation.
- Land the `readonly ref` caveat (§3.3.3): at the FFI boundary `readonly` cannot
  promise the data is stable, because the foreign side is outside the compiler's
  control.

**Exit criteria** (platform tests for each).

- Rank-1 and rectangular return descriptors bind their counts and extents to the
  declared foreign parameters.
- `ref`, `readonly ref`, and `copy` return ownership are distinguished, and a
  foreign allocation is released through its designated deallocator.
- `text` and `binary` return forms work, and a zero-count rank-1 reference
  preserves its pointer while a zero-product rectangular return is null.

## Phase 6 — Vector/matrix operator migration

**Migration audit (2026-11-18).** Per §4.2.8, the audit runs before any removal and
records the surface as it actually behaves. "Works" means verified by running a
probe program, not read off the documentation.

| Surface                   | Documented as                          | Actual behaviour today                                                                  | Array replacement                                                           |
| ------------------------- | -------------------------------------- | --------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| `vecN of T` (N = 2, 3, 4) | primitive vector type                  | works as parameter, return, field, optional, and array element; any element type parses | `array of T` / `2D array of T`; a fixed length comes from the extent clause |
| `vecN(a, …)` constructor  | vector literal                         | works, with contextual element typing                                                   | `[…]`, `[fill N elements with v]`, or a declaration extent                  |
| `debug v`                 | type and unit                          | works: `vec3(1, 2, 3) as vec3<f64> in <m>`                                              | array debug JSON (`type`, `unit`, `dimensions`, `values`)                   |
| `write v`                 | output                                 | **ICE** (`unsupported value type for output`)                                           | `write xs` prints `[1, 2, 3]`                                               |
| `v[i]`, `v.x`             | — (never documented)                   | no component access; `v[i]` reaches IR and **ICEs**                                     | `xs[i]` (1-based) works                                                     |
| `a ⋅ b` / `dot`           | all N, same inner type, units multiply | float works; **integer elements fail at runtime** (`SExt` on a float)                   | rank-1 arrays, any numeric element via scalar rules                         |
| `a ⨯ b` / `cross`         | `vec3` only, units multiply            | float works; **integer elements fail at runtime**                                       | rank-1 numeric arrays of length 3                                           |
| `s * v`, `v * s`          | supported (ARCHITECTURE and `lale.md`) | **rejected by semantic analysis**                                                       | scalar × array, array × scalar (new)                                        |
| `a + b`, `a − b`          | "existing component-wise" (§3.7)       | **runtime error**, followed by an ICE in `debug`                                        | same-rank, equal-extent element-wise (new)                                  |
| `v * v`                   | rejected                               | rejected with a helpful message                                                         | rank-1 × rank-1 rejected                                                    |
| `v == w`, `v != w`        | — (never documented)                   | semantic accept, **runtime error**                                                      | deep equality: counts, then elements with their own `==` (§3.1.2)           |
| `size of v`               | bytes                                  | **8** for `vec3<f64>` (wrong; 24 expected)                                              | `size of xs` reports bytes (24)                                             |
| `#type of v`              | type string                            | works (`vec3<f64>`)                                                                     | `array of f64`                                                              |
| `vecN of vecM`            | matrix                                 | broken: the inner type is lost (`vec3<vec3>`)                                           | `2D array of T` / jagged `array of array of T`                              |
| `array of vec3`           | —                                      | works: construction, indexing, element dot                                              | `array of array of T` (jagged) or `2D array of T`                           |

Implementation surface to remove or migrate:

| Area          | Files                                                                                                                         | Sites (approx.)                                            |
| ------------- | ----------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Grammar       | `lale.pest`                                                                                                                   | `vector_kind`, `vector_type`; `⋅`/`dot`/`⨯`/`cross` tokens |
| AST           | `ast/definitions.rs`, `ast/expr_parser.rs`                                                                                    | 9                                                          |
| IR            | `ir/types.rs`, `ir/instructions.rs`, `ir/module.rs`, `ir/printer.rs`, `ir/parser.rs`, `ir/builder.rs`                         | 37                                                         |
| Semantic      | `analyzer.rs`, `type_compatibility.rs`, `unit_analysis/mod.rs`, `unit_computer.rs`, `expression_analysis.rs`, `const_eval.rs` | 50                                                         |
| IR generation | `ir_gen.rs`                                                                                                                   | 40                                                         |
| Interpreter   | `interpreter.rs`                                                                                                              | 70                                                         |
| Tests         | 9 files                                                                                                                       | ~155 lines                                                 |
| Example       | `examples/complex.lale`                                                                                                       | 3 declarations, 2 `debug`                                  |
| Docs          | `ARCHITECTURE.md §5.20`/§5.21, `lale.md`, `ABI_SPECIFICATION.md §2`, `IR_SPECIFICATION.md`                                    | —                                                          |

**Findings that change what "migrate" means.**

1. Three surfaces documented as working never did: scalar × vector, component-wise
   `+` / `−`, and `write` of a vector. The array versions are **new
   implementations**, not migrations of working behaviour.
2. Integer dot and cross are broken today; §3.7 requires each element operation to
   follow the scalar rules. The array version must therefore be **correct**, not
   bug-compatible, and needs integer tests.
3. Vector equality and `v[i]` are accepted and then fail at runtime. Arrays must
   implement the deep-equality contract of §3.1.2 (counts, then elements with
   their own `==`; `NaN` follows the float rule; an element type without `==`
   makes the array comparison an error). Nothing working is lost; equality is a
   new implementation.
4. Non-numeric vectors (`vec3 of text`, `vec3 of pointer`) are constructible today.
   Arrays of those element types preserve construction, printing, and indexing,
   but a fixed length is no longer part of the type.
5. `size of` on a vector is wrong (8 instead of 24); arrays already report bytes.
6. Migrating `examples/complex.lale` changes the `debug` form on stderr. The
   recorded regression hash is over stdout, so it is expected to stay unchanged.

**Decisions resolved by the proposal.**

- **D1 — integer elements (answered, §3.7).** "The operation uses the
  corresponding scalar operation's type and unit rules for each element, with no
  implicit numeric conversion" (lines 2363–2368). The table says "same supported
  numeric element type" for dot, cross, and the matrix operations. Only
  `determinant` and `inverse` are floating-point-only, explicitly because "an
  integer matrix has no closed inverse in general" (lines 2410–2414). Implement
  all numeric element types through the scalar rules; checked arithmetic applies.
- **D2 — array equality (answered, §3.1.2).** "Array equality is deep, like
  assignment. `a == b` compares the counts, then the elements pairwise; `a != b`
  is its negation… Elements are compared with their own `==` — a nested array
  compares deeply, a `text` element compares as `text`, and a float element
  follows the ordinary float rule, `NaN` behaviour included… If the element type
  has no `==`, the array comparison is rejected" (lines 970–982). Implement it;
  do not reject it.
- **D3 — element-wise shape rule (answered, §3.7).** "Same rank and identical
  dimensions; element types must satisfy the corresponding scalar operator…
  mismatched shapes are rejected" (line 2377). The matrix and component-wise
  contracts apply to **rectangular** arrays only; a statically typed jagged
  operand is always rejected at compile time (lines 2620–2627).
- **D4 — runtime extents (answered, §3.7).** The analyser checks every statically
  knowable precondition; otherwise the generated operation checks runtime extents
  "before accessing payload elements or committing a result; a failed check is a
  fatal runtime failure in 1.0.0 (Annex B), not a partially completed result"
  (lines 2391–2397). Cross: "Length other than 3 is rejected statically when
  known, otherwise at runtime" (line 2380).
- **D6 — removal order (answered, §4.2.8, §3.7, §5.3).** The audit runs before
  removal; "migrate every supported operation to array operands; do not silently
  drop an existing operation"; the specialised forms "are removed with this
  design's array implementation; their supported operations are migrated"
  (lines 3096–3114, 2651–2653). Implement the array operators first, migrate
  in-repo users, then delete the vector types.

**D5 — version bumps at removal (decided: option a).** The two version axes are
independent:

- **Runtime ABI: 2.0** (`doc/ABI_SPECIFICATION.md`, changelog dated 2026-11-13,
  snapshot Lale v0.2.0). Its §1 says "any change to a layout rule or extern
  signature is a breaking change and requires a major-version bump". §2 lists
  `vec2<T>`, `vec3<T>`, and `vec4<T>` layout rows, so removing those types is a
  layout change → **ABI 3.0** by the letter of the rule.
- **IR text format: 1.1** (`IR_FORMAT_MAJOR = 1`, `IR_FORMAT_MINOR = 1`). §4.2.6
  of the proposal specifies the IR spelling but no version. Removing the
  `vec<T>` types and `buildvec*` / `extractvec*` instructions is breaking →
  **IR major 2.0**.

Decision: **option (a)** — bump both at 6e, following the written rules. When
6e lands, `doc/ABI_SPECIFICATION.md` moves to **3.0** and the IR constants become
`IR_FORMAT_MAJOR = 2`, `IR_FORMAT_MINOR = 0`. The alternative (folding the
removal into the existing 2.0 / 1.x records because the array redesign is
unreleased) was rejected: the ABI document's own rule is unconditional, and a
consumer of the v0.2.0 ABI is entitled to see a major bump when the vector
layouts disappear.

**Proposed increments.**

1. **6a:** element-wise unary and binary operations on arrays, scalar × array and
   array × scalar, and deep array equality, with static rank/shape/unit checks.
2. **6b:** `dot` and `cross` on rank-1 arrays, including integer elements, unit
   multiplication, and the empty-operand rules.
3. **6c:** matrix × matrix, matrix × vector, and `transpose`; `vector * matrix`
   and rank-1 × rank-1 rejection.
4. **6d:** `determinant` and `inverse` with the canonical §3.7 elimination,
   the optional result, and the P1.01/P1.02/P1.14/P1.15 cases.
5. **6e:** migrate tests and the example, remove the vector types everywhere, bump
   the IR format, update the docs, and re-adapt `roadmap.md` / `TODO.md`.

### 6a — Element-wise operations, scalar × array, deep equality (implemented)

**What landed.**

- **Semantic rules** (`check_array_binary_operation`, `analyzer.rs`). `+`, `-`,
  `/`, and `%` between two rectangular arrays of the same rank and element type;
  `s * a` and `a * s` for a scalar of the element type; component-wise `-`,
  `not`, and `invert` (`visit_unary`); deep `==` / `!=`. Every other operator on
  an array keeps a named diagnostic; two arrays of `*` are still rejected
  (`vector * vector` names `dot`/`cross`, `vector * matrix` names the missing
  row-vector operation).
- **Element-type rule.** The array rule is stricter than the scalar
  compatibility check on purpose: the element type is not visible inside the
  generated loop, so `scalar_operator_defined` names the supported element types
  (numeric for `+ - * / %`, the value-comparable set for `==`). A `bool` element
  has no `+`; an unsigned element has no unary `-` (the runtime's `Neg` rejects
  it); a struct or enum element has no array `==` (compare the elements
  explicitly).
- **Static shape check.** Extents are values, so the type string cannot answer
  "same shape?". The analyzer keeps `array_var_extents` (a name →
  `Option<Vec<u64>>` side table), records the declared extents or the literal's
  shape at a declaration, and **forgets** the shape on a whole-variable
  assignment, a `grow`, a `shrink`, or a conflicting re-declaration of the same
  name. A statically known mismatch is the M2.06 diagnostic ("requires identical
  dimensions; '2D array of i32' is 2×3 and … is 3×2"). A shape recorded as
  unknown is simply not used, so the check can only reject, never accept wrongly.
- **Runtime check.** When a shape is not statically known, code generation emits
  one `FailUnless` per dimension before reading any element; a failed check is a
  fatal runtime failure (Annex B), not a partial result.
- **IR generation.** A new array path (`try_generate_array_binary`,
  `try_generate_array_unary`) builds a fresh, zero-product-aware result payload
  and walks it in a loop, applying the _scalar_ instruction per element
  (`emit_scalar_element_operation` → `emit_int_add`/`_sub`/`_mul`, the scalar
  `zero_check` for `/` and `%`, `div`/`rem`), so checked overflow, the
  division-by-zero trap, and the float non-finite policy are shared with the
  scalar path by construction. No new IR instruction was introduced.
- **Operands.** A variable, global, partial index, field, or rvalue resolves
  through `dynamic_array_storage`; an array **literal** takes the other
  operand's array type (or the declaration's hint when both are literals), and a
  scalar **literal** takes the element type, so `a + [10, 20, 30]`, `2 * a`, and
  `a == [1, 2, 3]` all work.
- **Units** needed no change: the scalar rule per element means the existing
  `UnitComputer` rules (`+`/`-` equal units, `/` divides, `*` multiplies)
  already cover arrays.
- **Docs.** `doc/lale.md` gains an "Array Operations" subsection (element-wise,
  scalar × array, unary, shape rule, deep equality, units);
  `doc/ARCHITECTURE.md` gains §4.5.10 (the contracts and the static-shape side
  table) and a §4.7.10 bullet describing how the operations lower to ordinary
  instructions.
- **Tests.** `tests/runtime/array_operator_tests.rs` (16 tests: arithmetic on
  rank 1 and rank 2, scalar × array in both orders, floats, unary, deep
  equality including `text` and empty operands, per-dimension comparison, units,
  zero extents, the runtime extent check, `grow` invalidation, checked overflow,
  division by zero, and an IR round trip);
  `tests/semantics/semantic_error_coverage_tests.rs` gains M2.01/M2.02/M2.03/M2.06
  plus element-type and scalar-operand rejections (replacing the old blanket
  "no operator on a dynamic array" test).

**Decisions taken inside 6a (all consistent with §3.7).**

1. **The element-wise binary set is `+ - / %`.** §3.7 names component-wise `+` /
   `-` "for example" and delegates type and unit rules to the scalar operation;
   `/` and `%` are the same arithmetic family and are defined here so the set is
   closed and documented. `*` is deliberately **not** in it: §3.7 reserves `*`
   between two arrays for matrix multiplication.
   **Superseded (2026-11-24, C3-3):** `/` between two arrays is now rejected;
   the element-wise quotient is `⊘` (Hadamard division). The set is `+ - %`
   plus `⊘`.
2. **Matrix multiplication is not available yet.** Two rank-2 operands of `*`
   are rejected with "matrix multiplication of two rank-2 arrays is not
   implemented yet". This is a temporary diagnostic: 6c replaces it with the real
   operation, and the message names no workaround that 6a does not provide.
   `vector * vector` and `vector * matrix` keep their final (§3.7) messages; the
   `dot` / `cross` they name arrive in 6b.
3. **Array equality accepts the value-comparable element types only** (numeric,
   `bool`, `char`, `byte`, `pointer`, `text`). Enum and struct elements are
   rejected rather than compared by field identity: the interpreter's struct
   comparison is structural only for scalar fields, so accepting them would risk
   a silently wrong answer.
4. **The static-shape table is a side channel, not part of a type.** Extents
   remain values (2.1.10); the table only feeds the _rejection_ direction and is
   invalidated by every extent-changing operation.
5. **A literal operand takes its type from the other operand** (or from the
   declaration when both are literals). This mirrors the scalar literal rule and
   avoids a second, array-only spelling for literals.

**Known limits of 6a (carried into later increments).**

- `dot`, `cross`, matrix × matrix, matrix × vector, `transpose`, `determinant`,
  and `inverse` are 6b–6d; until they land, the operator diagnostics name them
  as the fix.
- A whole-array compound assignment (`a += b`) stays rejected; the message now
  names `a = a + b`, which works.
- The user guide documents the operators that exist now; the matrix-operation
  text lands with 6e, together with the vector-type removal.

### 6b — Dot and cross products on rank-1 arrays (implemented)

**What landed.**

- **Semantic rules** (`check_array_binary_operation`). `⋅` / `dot` and `⨯` /
  `cross` are the array operands' operators whenever at least one side is an
  array. Both operands must be rank-1, numeric, and have the same element type
  (M1.14: the empty case does not waive the element-type check). The dot
  product's length rule is the element-count equality, rejected statically when
  both counts are known (M1.06-style mismatches) and at run time otherwise. The
  cross product requires exactly three elements on both sides, so the empty case
  is rejected (M1.13) rather than treated as a special vector.
- **Result types.** `expr_type_with_context` and `lookup_expr_type` return the
  _element_ type for `dot` on arrays, so a declaration, a parameter, or a
  returned value is typed as the scalar. `cross` keeps the array type.
- **Units** need no new rule: `UnitComputer` already multiplies the units for
  `Dot`/`Cross`, which is the §3.7 contract — `<m>` ⋅ `<s>` is `<m*s>`, and a
  cross product of two `<m>` vectors has `<m*m>` elements.
- **IR generation** (`emit_array_dot`, `emit_array_cross`). The dot product
  allocates an accumulator of the element type, initialised to the additive
  identity (`const_zero_of`), then adds the pairwise products in index order using
  the checked integer instructions or the float instructions — so integer
  elements are correct (they failed at run time on vectors), overflow traps, and
  two empty operands give `0`. The cross product checks the length at run time,
  reads the six components, computes the three differences of products with the
  checked scalar instructions, and builds a fresh three-element result
  descriptor. Both products are ordinary instruction sequences; no new IR
  instruction was introduced.

**Decisions taken inside 6b.**

1. **A dot or cross result is never implicitly converted.** The element type of
   the result is exactly the element type of the operands; a differing numeric
   type is rejected before code generation.
2. **The dot sum order is index order, one rounding per operation.** This is the
   bit-determinism contract (§3.7): a future AOT backend must accumulate in the
   same order. Documented in `ARCHITECTURE.md §4.7.10`.
3. **Two literal operands take the result's declared element type.** `var d as
f64 = [1.5, 2.0] dot [2.0, 4.0]` types both literals as `array of f64` from
   the scalar declaration hint (`literal_vector_hint`); without a hint the
   literals remain untyped and the existing "literals need a type" diagnostic
   applies.
4. **A cross product's runtime length check runs before any element is read**,
   like the other extent checks, so a wrong-length operand is never partially
   consumed.

**Known limits of 6b.**

- Matrix × matrix, matrix × vector, and `transpose` remain 6c; `m * m` still
  reports "not implemented yet".
- The user guide documents `dot` and `cross` for arrays; the vector-type
  sections (dot/cross on `vec3`) are updated or removed in 6e.

### 6c — Matrix products and `transpose` (implemented)

**What landed.**

- **Semantic rules** (`check_array_binary_operation`). `*` between two arrays
  now has the matrix meaning: rank-2 × rank-2 requires the left column extent to
  equal the right row extent, rank-2 × rank-1 requires the matrix's column
  extent to equal the vector's length, and both need the same numeric element
  type. A rank-1 left operand keeps its rejection (`v * w` names `dot`/`cross`,
  `v * m` names the missing row-vector operation); a rank-3 operand is rejected
  as "not a matrix product". The inner-extent rule is checked statically when
  both shapes are known — a zero extent is a value, not a wildcard (M1.03) — and
  by the generated code otherwise.
- **Result types.** `expr_type_with_context` returns rank 2 for matrix × matrix
  and the rank-1 spelling for matrix × vector; `lookup_expr_type` does the same,
  including the case where the right operand is an array literal (whose rank
  comes from its nesting).
- **`transpose`** is a built-in call rather than an operator: Lale has no infix
  spelling for it and no generics for a library implementation, so
  `visit_fn_call_expr` validates one rank-2 argument, `expr_type_with_context` /
  `lookup_expr_type` answer with the rank-2 result, `compute_fn_call_unit` keeps
  the argument's unit, and IR generation recognises the name directly.
- **IR generation.** `emit_matrix_product` dispatches on the right operand's
  rank; `emit_inner_sum` performs the Σ products with the checked scalar
  instructions (so integer elements are exact and overflow traps), starting from
  the additive identity, which is why a zero inner extent yields zeros (M1.01,
  M1.02, M1.06, M1.07). `try_generate_array_transpose` builds a fresh compact
  block with the extents swapped and deep-copies an owning element type; a
  zero-extent source yields an empty result with no allocation (M1.08, M1.09).
- **Literal operands.** `resolve_array_operand` now derives an array literal's
  rank from its own nesting (`literal_array_rank`), so `m * [1, 2]` types the
  literal as rank 1 instead of inheriting the matrix's rank 2.
- **IR round-trip fix (pre-existing defect).** `expect_struct_name` in
  `src/ir/parser.rs` could not read a rank-prefixed descriptor name
  (`buildstruct %2D array<i32> { … }`): the rank token and `array` are separate
  tokens, so the parser stopped after `2D` and then failed on `{`. Any rank-2
  array value failed `--roundtrip`; 6c is the first increment that emits one in
  a round-tripped test. Fixed by merging the rank token with `array`.
- **Proposal fixture spelling.** §7.6's fixtures wrote the unit before the
  extent clause (`in <m> of 2 by 0 elements`). The grammar takes `in <m>` last
  (`of 2 by 0 elements in <m>`, unchanged since Phase 2), so the three affected
  fixture lines were corrected; no rule changed.

**Decisions taken inside 6c.**

1. **`transpose` is a compiler-recognised built-in, not a stdlib function.** A
   generic library implementation is impossible without generics, and a
   per-element-type set of functions would not be the §3.7 contract. The name is
   reserved in the same way as `text(...)` / `binary(...)`.
2. **`transpose` accepts any element type** (the operation does not use the
   scalar operators) and deep-copies owning elements; the matrix products remain
   numeric-only because they are defined through the scalar `*` and `+`.
3. **The matrix product's accumulation order is row-major, inner index
   ascending** — the same bit-determinism contract as the dot product, recorded
   in `ARCHITECTURE.md §4.7.10`.
4. **A zero inner extent allocates the output and fills it with zeros only when
   the output itself is non-empty.** The output extent pair decides allocation;
   the inner extent only decides how many terms the sum has.

**Known limits of 6c.**

- `determinant` and `inverse` remain 6d (the P1 group is theirs).
- `transpose` of a bare nested literal is rejected: a literal has no element
  type without a declaration, so it must be bound to a 2D array variable first.
- `vector * matrix` stays rejected by design (§3.7); `transpose(m) * v` is the
  explicit spelling.

**Work items.**

- Run the migration audit (§4.2.8) before removing anything: inventory every
  `vec2`/`vec3`/`vec4`/matrix operation in `ARCHITECTURE.md §5.20`, the
  compiler, examples, and tests — recording operand rank, extent constraints,
  element-type requirements, unit rules, spelling, and static-vs-runtime shape
  checks. Migrate every supported operation; never drop one silently.
- Remove `vector_type` from the grammar and `IrType::Vec2`/`Vec3`/`Vec4` from
  the IR, and migrate literals/constructors to array forms.
- Implement the array-aware operations of §3.7 — component-wise unary/binary
  operations, dot and cross products, matrix × matrix, matrix × vector,
  `transpose`, `determinant`, and `inverse` — with identical contracts. The one
  deliberate spelling exception: plain `*` between two rank-2 numeric arrays is
  matrix multiplication, and `matrix * vector` is valid, but `vector * matrix`
  is rejected (no implicit row-vector operation) (§4.2.8). The canonical
  elimination algorithm in §3.7 (iterating `k = 1 … n`, including the final
  diagonal pivot) is the normative reference.
- The operator/diagnostic rename (§4.2.14) landed in Phase 2b; Phase 6 consumes
  `.elements` / `.dimensions` / `size of` in the migrated vector/matrix
  operations.
- Re-adapt `roadmap.md` and `TODO.md` (§4.2.8): retire `[T-009]`
  (`matN`/`matNxM`), reword `roadmap.md §3.2 item 11`, and bring
  `roadmap.md §3.2 row 16` and `TODO.md [T-038]` into line with the rank-1 +
  rectangular model.
- **AOT is not a prerequisite.** Implement the canonical §3.7 algorithm
  deterministically in the interpreter now — round-to-nearest-even, no fused
  multiply-add, no extended precision, gradual underflow, no flush-to-zero. A
  deterministic interpreter satisfies the bit-determinism contract by
  construction. Cross-backend Tier C comparison with a future AOT backend is
  deferred until AOT exists; the canonical algorithm is the shared reference
  that guarantees eventual agreement.

**Exit criteria.**

- Every specialised vector/matrix operation has an array-operand equivalent with
  rank/shape/element-type/unit checks; the full operator inventory is migrated
  with no silent drops.
- The determinant/inverse contract (§3.7) is implemented bit-deterministically
  in the interpreter, including the NaN exception; P1.01, P1.02, P1.14, and
  P1.15 pass. Cross-backend Tier C verification is deferred to when AOT exists.

### 6d — `determinant` and `inverse` (implemented)

**What landed.**

- **Two dedicated IR instructions.** `Determinant { dst, src, element }` and
  `Inverse { dst, src, element }` (src/ir/instructions.rs), with their printer
  forms (`{dst} = determinant {src}, {element}`) and parser arms. `src` is the
  rank-2 descriptor **address** — the same convention `Destroy` uses — so the
  interpreter reads the four ABI words (`ptr`, `rank`, `count_1`, `count_2`)
  from memory instead of receiving a descriptor value.
- **The interpreter implements the canonical elimination** (§3.7) directly:
  `read_square_matrix`, `factorize_matrix`, `solve_inverse`, and
  `build_matrix_value`. Pivot selection is lowest NaN row, otherwise largest
  magnitude, ties to the lowest row; singularity is an **exactly zero** pivot;
  elimination runs `k`, then `i`, then `j` ascending and substitution ascending
  in the forward and descending in the back pass. The arithmetic is plain `f64`
  (round-to-nearest-even, no fused multiply-add, no tolerance) and deliberately
  does **not** call the scalar non-finite trap: §3.7 defines the result as
  whatever IEEE 754 produces.
- **The optional result.** `Inverse` writes `Value::Optional { is_some: false }`
  when singular and, when present, the named struct `optional_<rank-2 array>`
  with `{is_present: true, value}` — exactly the shapes `build_optional_none`
  and `build_optional_wrap` produce, so `has value`, `value of`, `Store`, and
  the optional-array destructor already understand the value. A `0 × 0` operand
  yields a present empty descriptor (M1.11).
- **Semantic rules** (`visit_fn_call_expr`). Exactly one argument; rank 2;
  element type `f16`/`f32`/`f64`; a statically known non-square shape is
  rejected; `determinant` additionally applies the unit rule. An untyped
  literal gets the same "bind it to a 2D array variable first" wording as
  `transpose`. Typing lives in `expr_type_with_context` and `lookup_expr_type`
  (`determinant` → element type, `inverse` → `<rank-2 spelling>?`).
- **The unit rule** is in `compute_fn_call_unit`: `determinant` raises the
  element unit to the _static square extent_ and `inverse` takes the
  reciprocal. `UnitComputer` now takes the analyzer's `array_var_extents` map
  (the only shape source it has), so the exponent matches what semantic
  analysis verified. M2.05 is enforced by `check_determinant_unit_rule`, which
  rejects a unit-bearing operand whose extent is not a compile-time constant
  and names both fixes.
- **IR generation.** `try_generate_array_determinant` /
  `try_generate_array_inverse` share `matrix_operand`, which resolves the
  operand through `dynamic_array_storage` (so references, copies, partial
  indexes of stored 3D fields, and stored optionals all work) and emits the
  runtime squareness check as a `cond_br` to `emit_runtime_abort` before any
  element is read. The inverse's owning result is registered as a statement
  temporary, so it is released unless a consumer claims it.
- **Pre-existing defects fixed in passing** (each blocked a 6d verification
  step, and each has a regression test):
  1. **Global float array constants lost their element type across
     `--roundtrip`:** the printer wrote `2` for `2.0` and the parser rebuilt an
     integer, so a `[2.0, 0.0]` global read back as denormals. `format_constant`
     now prints floats with `{:?}` (`2.0`, `inf`, `NaN`), which round-trips.
  2. **`value of` a stored optional released the origin's payload:** the output
     path and the rvalue-materialisation path of
     `dynamic_array_operand_storage` registered a borrowed descriptor as an
     owned temporary, so a second read saw zeros. Both now consult
     `expr_reads_stored_owning_value`, the same predicate bindings use.
  3. **`transpose(ref to m)` aborted:** the borrowed branch of
     `dynamic_array_operand_storage` returned the _loaded descriptor value_ where
     an address is expected. It now returns the reference value itself (the
     address of the descriptor copy), which also fixes `determinant(ref to m)`.

**Decisions taken inside 6d.**

1. **The elimination is an instruction, not generated loops.** Bit-determinism
   is the contract (§3.7, §4.7.10): a loop lowering would put the algorithm in
   each backend's code generator and invite divergence in the pivot rule and the
   update order. The instruction makes the algorithm the semantics.
2. **`src` is an address, not a descriptor value.** Descriptors are stored as
   four separate words, so a value operand would have to be reconstructed by a
   load that the memory model does not define for descriptors; `Destroy` already
   takes the address, and IR generation resolves storage anyway.
3. **The squareness check is always emitted.** A statically known square shape
   makes the check redundant, not wrong, and skipping it would make the IR shape
   depend on analyzer state that IR generation does not have.
4. **The unit exponent comes from the analyzer's shape table.** Extents are
   values, not part of a type, so `UnitComputer` cannot derive them from the
   symbol table alone. Passing the map keeps one source of truth; a shape the
   map does not know yields `Unknown`, which is exactly the case M2.05 already
   rejects for unit-bearing operands.
5. **`#unit of determinant(m)` is now expressible.** `UnitOf` resolves an
   expression operand, so P1.10's compile-time check is written directly
   (`write #unit of determinant(m)` → `<K³>`) and the negative case is a
   semantic-error test. `p1_10_determinant_unit_is_static_for_a_fill` pins it.

**Known limits of 6d.**

- The array-design limits found in this phase are consolidated in
  [Open points (array design)](#open-points-array-design). A-1 (shape table) and
  A-3 (`ref` parameter fed a struct field) were fixed in the follow-up work; A-5
  (`--dump-pivots`) is now implemented (2026-11-22).
- General language limits found in this phase are tracked in `TODO.md`: [T-047]
  (reciprocal unit spellings). [T-046] (`#unit of` over expressions, which
  blocked P1.10 / M1.01) is closed: the expression form works and P1.10 has a
  direct test.
- ~~A function returning an element-wise array as an optional leaks one
  payload.~~ **Fixed with the 6e follow-up**: an owned rvalue now transfers
  through the optional result, so `return a + b` in an `array of f64?` function
  is leak-free (verified with variable operands and with literals).

**Verification.** `cargo clippy --workspace --all-targets -- -D warnings` is
clean; `cargo build --workspace` then `cargo nextest run --workspace` pass
(3917 tests, 0 failed); `cargo test --workspace --doc` passes; `examples/
complex.lale` is byte-identical plain and under `--roundtrip`
(`76dfd17c…a30b`); `lale-validate` is unchanged at **0 HIGH / 11 MEDIUM /
150 LOW (161)**. The new fixtures live in `tests/runtime/
array_operator_tests.rs` (`determinant_of_small_matrices`,
`inverse_returns_the_optional_matrix`,
`optional_payload_reads_do_not_release_the_origin`,
`determinant_underflow_is_not_singularity`, `determinant_uses_no_tolerance`,
`determinant_and_inverse_accept_non_finite_entries`,
`determinant_runtime_shape_must_be_square`,
`determinant_and_inverse_follow_the_unit_rule`,
`determinant_accepts_references_copies_and_fields`,
`global_float_array_constants_survive_ir_roundtrip`) and in `tests/semantics/
semantic_error_coverage_tests.rs` (M2.04 twice, M2.05, static non-square, rank
1, rank 3, untyped literal, unit mismatch).

### 6e — Vector-type removal, version bumps, migration (implemented)

**What landed.**

- **The vector surface is gone from the compiler.** Removed: the grammar rules
  `vector_kind` / `vector_type`; `BaseType::Vec2/Vec3/Vec4` and
  `TypeName.inner_type`; `IrType::Vec2/Vec3/Vec4`; the `Cross`,
  `BuildVec2/3/4`, and `ExtractVecElement` instructions (with their builder,
  printer, and parser arms); the interpreter's `Value::Vec2/3/4`, their
  arithmetic/comparison/copy/format/destroy arms, and `Value::extract_float`;
  the semantic vector rules in `type_compatibility.rs`, `unit_analysis`, the
  analyzer (dot/cross messages, `vecN` constructor checks, heap-ownership and
  reference-path walks), and IR generation (constructor handling, type
  spellings, size, deep-copy and ownership predicates, `format_vec_value`).
- **`Instruction::Cross` was removed with them.** A cross product reaches IR
  generation only through the array path (generated loops); on scalars semantic
  analysis rejects it and IR generation treats it as unreachable. `Dot` stays
  for the scalar product.
- **Version bumps (D5, option a).** `IR_FORMAT_MAJOR = 2`, `IR_FORMAT_MINOR = 0`;
  `doc/ABI_SPECIFICATION.md` is **3.0** with a changelog entry and the three
  vector layout rows deleted. `doc/IR_SPECIFICATION.md` documents 2.0 and the
  `determinant` / `inverse` instructions (missing from the 1.1 text).
- **Migration.** `examples/complex.lale` uses `array of f64` for its vector
  section; its stdout hash is unchanged (`76dfd17c…a30b`) because `debug`
  writes to stderr, where the vector rendering became the array JSON form.
  Vector-specific tests were migrated (parser dot/cross execution, declaration
  and parameter forms, IR round trip, unit-analysis dot rules) or replaced by
  array equivalents; whole-input parser tests assert that `vecN of T` no longer
  parses.
- **Docs.** `ARCHITECTURE.md` §5.20 is rewritten as "Vectors and Matrices Are
  Arrays" (decision, rationale, compile-time table, glyph rules, grammar);
  the IR type/instruction tables, the ABI layout table, the by-value copy table,
  and the aggregate-parameter warning note are updated. `doc/lale.md` replaces
  the "Vectors and Dot/Cross Product" section with "Vectors and Matrices".
  `roadmap.md` §3.2 item 11 and `TODO.md [T-009]` are retired (matrices are
  rank-2 arrays); `TODO.md [T-038]` is refreshed to the actual phase status.

**Decisions taken inside 6e.**

1. **`vecN of T` is removed at the grammar, not kept as a parse-only shim.**
   A reference to it is now a parse error; the alternative (parsing the old
   spelling and rejecting it in semantic analysis, like `view of T`) would keep
   the type family in the AST for a diagnostic only. The whole-input parser
   test records the removal.
2. **`Value::extract_float` is deleted rather than kept test-only.** Its only
   remaining callers were the vector unit tests, so keeping it would have been
   dead code with a `#[cfg(test)]` excuse.
3. **The matrix operations are documented in the IR spec now.** 6d added
   `Determinant` / `Inverse` to the printer and parser but not to
   `IR_SPECIFICATION.md`; 6e's version bump is the natural point to record them.

**Follow-up fixes (same increment).** 6e surfaced two pre-existing ownership
failures in the optional-array paths; both are fixed, together with a third one
the fix uncovered, and each has a regression test.

1. **An owning array now converts to an optional-array parameter.** A call such
   as `f(xs)` against `fn f(v as array of T?)` previously reached "Unsupported
   type conversion from Ptr(...) to Optional(DynamicArray ...)", because only a
   bare array parameter had an ownership-aware argument path. The argument loop
   now builds the optional value under the same rules as an `array of T?`
   binding — a literal is constructed in place, a stored value is copied, and an
   owned rvalue is moved — and a by-value optional-array parameter adopts what
   it receives instead of copying it a second time, so the callee's frame
   cleanup releases exactly one payload. Test:
   `test_optional_array_parameter_accepts_an_owning_array` (lvalue, call result,
   literal, and a `nothing`-valued variable; plain run, no leak).
2. **A returned array literal transfers its payload through the optional
   result.** `return [1, 2, 3]` in a `returns array of T?` function used to
   deep-copy the literal and leave the original allocation behind. The
   optional-array return branch now follows the bare-array branch exactly: a
   local is cleared and moved, a global or borrowed value is copied, and an
   owned rvalue is wrapped as-is. Test:
   `returning_an_array_literal_through_an_optional_moves_the_payload` (1D and
   2D, plain and `--roundtrip`, no leak).
3. **Reassignment from a call keeps the moved payload alive.** `o = make()` —
   an optional target and a call result that owns its descriptor — released the
   call's payload at statement end while the optional still pointed at it, so
   the next `value of o` read freed memory. The wrap helper now claims the
   descriptor temporary when it moves it. Test:
   `reassigning_from_a_call_moves_the_payload`.

Two round-trip tests that had been weakened around these defects are restored:
`test_roundtrip_with_optional_array_parameter` passes an owning `2D array of
f64` again, and `test_roundtrip_with_optional_array_local` calls a function
that returns an array literal through the optional form.

**Known limits (still open).**

- No open array-design limit belongs to 6e: A-3 (a `ref` parameter fed a struct
  field) is resolved.
- General limits carried from 6d are tracked in `TODO.md`: [T-047] (reciprocal
  units); [T-046] (`#unit of`) is closed.

**Verification.** `cargo clippy --workspace --all-targets -- -D warnings` is
clean; `cargo build --workspace` then `cargo nextest run --workspace` pass
(3867 tests, 0 failed); `cargo test --workspace --doc` passes (13 passed, 1
ignored); `examples/complex.lale` is byte-identical plain and under
`--roundtrip` (`76dfd17c…a30b`); `lale-validate` reports **0 HIGH / 11 MEDIUM /
139 LOW (150)** — five fewer LOW findings than 6d, because the removed
instructions and value variants carried five silent-`unwrap_or` sites — and its
IR coverage is 100% over 86 instructions (was 91). The follow-up fixes add four
tests (3863 → 3867) and change neither the example hash nor the validator
counts.

## Phase 7 — The `C` modifier and integration (implemented)

**Goal.** Complete the export side, without blocking the Phase 5 import work.

**What landed.**

- **Grammar.** `fn_def` accepts the contextual marker:
  `(kw_export ~ ms_ln ~ (kw_c ~ ms_ln)?)? ~ kw_fn`. `kw_c` is referenced only
  there, so `C` stays an ordinary identifier (`var C as i32 = 5`, `fn C()`,
  `export fn C()` all parse — §3.6's no-reserved-words rule).
- **AST.** `FnDefStmt.is_c_abi`, set by the builder from the `kw_c` token.
- **Linkage.** `ast::Linkage::ExportC`, stored as `'export_c'`. The IR linkage
  stays three-valued (`Export`): a C symbol is an exported symbol whose ABI
  follows from the types. The two existing `linkage = 'export'` export queries
  therefore exclude a C export automatically — exactly the C/Lale split.
- **Naming.** The IR function and the linker symbol use the **plain** name; the
  symbol-table key stays mangled (`name_paramtypes`), because that key also
  scopes the function's parameters (`variables.function_qualified_name` is a
  foreign key). Call sites map `export_c` to the plain name, exactly like an
  import.
- **Type rules** (`src/semantic_analysis/c_abi.rs`, shared by semantic analysis
  and IR generation). Allowed: `i8`–`i64`, `u8`–`u64`, `f32`, `f64`, `byte`,
  `bool`, `pointer`, and a user `type` whose fields are all allowed — `inline
array` fields are checked through their element type, and the `is_inline` flag
  is now persisted in `type_def_fields` so an imported type is checked the same
  way. Rejected: `array of T`, `text`, `binary`, `T?`, enums, references
  (including a `ref` parameter), `f16`, `char`, and a `type` with an owning
  field. Every problem is reported with its source location.
- **Name uniqueness.** A C export's plain name must be unique in its module
  (analyzer map) and across modules (symbol database); a Lale function whose
  mangled name equals an existing C symbol collides too. IR generation repeats
  both checks, so a dependency module — whose semantic diagnostics are not the
  root module's — fails loudly instead of exporting an incompatible symbol.
- **`use`.** A C export is not part of the Lale module API: `use` reports "is a
  C-ABI export, not a Lale module export" instead of a generic "not exported".
- **Docs.** `lale.md` (Export Symbols: the two forms, the allowed/rejected type
  table, the visibility rule; Type Mapping: the full scalar table plus
  `f16` / `char`), `ARCHITECTURE.md` §4.6 (the naming table and the C-ABI export
  paragraph) and the §4.2.9 terminology note ("reference", not "borrow"),
  `ABI_SPECIFICATION.md` §4 (the reverse direction), `TODO.md` [T-038] and
  [T-030] row 22.

**Decisions taken inside Phase 7.**

1. **The ABI is a linkage class, not a name convention** (D1a). A separate `abi`
   column was the alternative; keying on `'export_c'` reuses the single field
   the export queries already read, so the C/Lale split needs no query change.
2. **The symbol key stays mangled.** Storing the plain name as
   `functions.qualified_name` breaks the parameter foreign key, which uses the
   same key. The plain name is therefore an IR-level mapping, applied at the
   definition and at every call site.
3. **The C-compatible set is explicit and rejects undocumented forms** (D2b):
   the wider scalar table (documented in `lale.md` in this increment),
   `pointer`, and structs of allowed fields. `text` / `binary` are _marshaled_ at
   the boundary, an enum has no published tag/union layout, and a `type` with an
   owning field would cross an allocator boundary Lale cannot honour.
4. **A C export is not `use`-importable** (D4): `export fn` is the Lale API and
   `export C fn` the C API. C has one flat name space, so the plain name must be
   unique program-wide (D3). A same-module call is an ordinary call.

**Known limits (still open).**

- The module API is not enforced at call sites, so the C/Lale split is enforced
  through `use` only; tracked in `TODO.md` [T-049].
- C-side linkage is structurally verified until an AOT backend exists (A-7 in
  [Open points (array design)](#open-points-array-design)).

**Exit criteria.** An `export C fn` is emitted as an exported IR function under
its plain name and its signature is restricted to C-compatible types; the
import/export split is respected (`use` excludes it, and the Lale-ABI export is
unchanged). A native AOT backend links against the plain symbol when it
lands.

**Verification.** `cargo clippy --workspace --all-targets -- -D warnings` is
clean; `cargo fmt --check` is clean; `cargo build --workspace` then
`cargo nextest run --workspace` pass (3884 tests, 0 failed);
`cargo test --workspace --doc` passes (13 passed, 1 ignored);
`examples/complex.lale` is byte-identical plain and under `--roundtrip`
(`76dfd17c…a30b`); `lale-validate` reports **0 HIGH / 11 MEDIUM / 139 LOW
(150)** — flat against 6e — with IR coverage 100% over 86 instructions. Phase 7
adds 17 tests (`tests/declarations/export_c_tests.rs`).

## Open points (array design)

These are the known gaps that belong to the array design itself. General
language issues found while implementing it are tracked in `TODO.md`; the last
subsection lists them so the split stays visible.

### A-1 — The static shape table is keyed by variable name

**✅ Resolved.** The table is now function-local: the analyzer clones it on entry
to a function body and restores the outer table on exit, so module-scope shapes
stay visible while two functions' locals can no longer poison each other. The two-
function case now reports a compile-time error naming both shapes (`2×1` vs `1×2`).

The table maps a **name** to its statically known extents and is shared by every
function in a module (`array_var_extents` in the analyzer). A second declaration
of the same name with a different shape poisons the entry to `None`, so inside
the later function a statically knowable mismatch is no longer a compile error:
two functions each declaring `a` (shapes `1×2` then `2×1`) and `b` (`1×2`) make
the second `a + b` fail at **run time**, with a message that omits the
dimensions. §8.1.2 requires statically knowable incompatibilities to be
compile-time errors. The behaviour is conservative — it never miscompiles — so
the loss is a downgraded diagnostic.

_Fix:_ key the table by the function scope together with the name, keep the
poisoning rule for genuine shadowing inside one function, and add the two-
function regression test.

### A-2 — Allocation-failure injection and cleanup stop at `__lale_malloc_u64`

**✅ Resolved.** `--alloc-fail-at` now counts the interpreter's own **copy**
allocations as well as the compiled `__lale_malloc_u64` sites, and a copy that
fails partway releases every buffer it built.

What changed:

- The allocation cap is shared: `allocation_capped` is consumed by
  `__lale_malloc_u64` and by the interpreter's `DeepCopy` allocations (a `text`
  copy's bytes, a `binary` copy's bytes, and an array payload's `alloc_raw`).
  Literal bytes and `concat` results are not copies and stay outside the cap.
- A nested copy no longer falls back to a word-level `DeepCopy` for a
  scalar-element row: inside an enclosing copy every level allocates through the
  checked sites, so an inner failure runs the compiled cleanup chain
  (`emit_partial_copy_cleanup`) and the residual is exactly the source's buffers.
- Owning elements are copied through a **checked** leaf copy
  (`emit_checked_bytes_copy`: allocate, copy the bytes, terminate, rebuild), so a
  failing `text` / `binary` element allocation is a compiled check too. The same
  path runs for a `text`/`binary` field of a struct element.
- An interpreted copy failure reports the heap residual under the cap, the same
  way the compiled `failunless` path does, so both are measured alike.

Z3.17's sweep now covers a nested array of scalar elements, a `text` element's
bytes, and the nested owning-element case; each test sweeps every allocation the
program makes until the cap is past it, and asserts that a literal failure leaves
nothing behind and that every copy failure leaves the source's buffers only.

**Known limit — closed (2026-11-27).** The original note said an `Optional(T)`
element whose payload is a `text` still copies through the interpreter's
`DeepCopy`. The C4-3 probe showed the limit was broader and not
optional-specific: a type that owned only `text` / `binary` / optional payloads
(no dynamic array) lowered its whole copy to `DeepCopy`, and the compiled struct
copy did not track the fields it had already built. The copy dispatch now uses
the compiled path for every owning aggregate, and the cleanup chain records each
completed value (struct field, optional payload, call argument, parameter, fill
slot). Enum copies dispatch on the active variant and are compiled too; the
remaining enum limitation is in the text destructor, not the copy (see C4-3).

#### The original defect

`--alloc-fail-at N` failed the _n_-th `__lale_malloc_u64` call, and every
constructor site the compiler emits used that helper, so the generated copy-chain
(Z3.17) was fully testable. The interpreter's own allocations were invisible to
the cap — notably those inside `DeepCopy`, which is how a scalar-element array's
buffer and a `text` element's bytes are copied. Those paths had no compiled
failure check and no cleanup chain. Consequences: (a) a nested
`array of array of i32` copy was only cap-testable at its outermost allocation,
and (b) an out-of-memory inside `DeepCopy` aborted without releasing the buffers
the enclosing copy already allocated, while Annex B requires that they "are
released before the program aborts".

### A-3 — A `ref` parameter whose argument is a struct field loses the descriptor

**✅ Resolved.** `generate_ref_arg_address` sent a member access to
`generate_pointer_to`, but a struct's array field is stored as a descriptor _value_,
so the field's address is not a descriptor. A member-access argument to an array
`ref` parameter now goes through `generate_ref_to`, which materialises the
descriptor copy the by-value path uses. `count(grid.values)` returns 3.

`count(grid.values)` with `fn count(ref xs as array of i32)` sees **zero**
elements, from both a by-value and a `ref` struct parameter; the same call to a
by-value `fn count(xs as array of i32)` returns the correct count. The array
field's descriptor is not carried into the reference argument. Pre-existing; the
workaround is a local copy (`var row as array of i32 = grid.values`).

_Fix:_ make the reference-argument address path resolve an owning array field to
the descriptor materialised for the field (the path the by-value argument
already uses), and add a test for the `ref` parameter with a by-value and a
`ref` struct origin.

### A-4 — `transpose` of a bare nested literal is rejected with a rank message

**✅ Resolved.** The rank message now carries the fix when the operand has the
jagged rank-1 spelling: _"Bind the nested literal to a 2D array variable first,
e.g. `var m as 2D array of i32 = [[1, 2], [3, 4]]`"_.

`transpose([[1.0, 2.0], [3.0, 4.0]])` reports "requires a 2D array;
'array of array of f64' has rank 1". The rejection is correct — a literal has no
type without context (§2.1.10) — but the message does not name the fix (bind the
literal to a `2D array of f64` variable first). _Fix:_ extend that diagnostic
with the declaration hint, like the other literal-needs-a-type messages.

### A-5 — `--dump-pivots` (P1.12) is not implemented

**✅ Resolved (2026-11-22).** `lale run --dump-pivots` (and `lale test
--dump-pivots`, hidden from `--help`) prints the full elimination trace of every
`Determinant` / `Inverse` to stderr: one line per pivot selection
(`pivot column=<c> row=<r> value=<v>`) and one per elimination update
(`eliminate row=<i> column=<j> value=<v>`), 1-based, with the shortest
round-trip float spelling. A singular matrix's exactly-zero pivot is reported
before the routine gives up. The hook is off by default. Covered by
`p1_12_dump_pivots_reports_the_elimination_trace` and
`p1_12_dump_pivots_shows_the_tie_and_the_singular_pivot` in
`tests/runtime/array_operator_tests.rs`.

The cross-backend half of P1.12 still activates with the second backend: it must
reproduce the same trace for each fixture.

### A-6 — Cross-backend Tier C is unverified until an AOT backend exists

**⬜ Open — blocked on the AOT backend; no action is possible before it.**

§7.1.1 defines Tier A/B/C as comparisons **across backends**. With one backend
there is nothing to compare: the interpreter is the reference, and the
bit-determinism contract (§3.7) is enforced by code and checked within that
backend. The obligation activates with the second backend; it must reproduce
the same pivot sequence, zero/non-zero classification, and result bits.

### A-7 — A C-ABI export's C-side linkage is verified structurally only

**⬜ Open — blocked on the AOT backend; the C-side half cannot be executed before it.**

Phase 7 verifies that an `export C fn` is an exported IR function under its
plain name, and that it is callable from Lale inside its module. No C caller
exists until an AOT backend can emit the symbol, so the "callable from C" half
of the exit criterion is structural, not executed.

### A-8 — A fill nested inside an element list is broken in both literal shapes

**✅ Resolved.** Phase 8 replaced the bracketed fill with a declaration clause, so
a fill inside an element list is no longer expressible: the parser rejects it.
The jagged run-time crash and the two misleading messages are unreachable.

`[fill N elements with v]` worked at a declaration or `grow` head and as a
stand-alone value, but nesting it inside an outer array literal reached neither
a working construction path nor a correct diagnostic. Three outcomes, all
reproduced:

- **Jagged outer literal, several rows.** `var j as array of array of i32 =
[[fill 2 elements with 0], [fill 2 elements with 0]]` parses and then fails at
  run time with `Eq: operand type mismatch — expected matching types, got
Some(Pointer(…)) and Some(Uint(0))`, followed by `Condition value 30 not
found`; the run also reports 12 leaked allocations. A mixed literal
  (`[[fill 3 elements with 0], [1, 2]]`) fails the same way with 13 leaks.
- **Jagged outer literal, one row.** `var j as array of array of i32 =
[[fill 3 elements with 0]]` is rejected with “`[fill with ...]` cannot
  initialise a dynamic array; use `[fill N elements with ...]`” — although the
  count _is_ present, so the nested path has lost it.
- **Rectangular outer literal.** `var g as 2D array of f64 =
[[fill 2 elements with 0.0], [fill 2 elements with 0.0]]` is rejected with two
  messages: “array fill count must be an integer, got '[]'” and “fill
  initialises a rank-1 array; a multi-dimensional array needs a nested list”.

Consequence: the natural spelling of a jagged matrix whose rows are uniform is
unwritable, and a rank-3 jagged fill of a uniform block needs a temporary:

```lale
var blk as array of array of i32 = [[0, 0, 0, 0], [0, 0, 0, 0]]
var jag as array of array of array of i32 of 3 elements filled with blk
```

A run-time crash in one shape and two misleading compile errors in the other
mean that no user can discover the limitation from the diagnostics.

_Fix — settled by the fill-syntax decision._ `rectangular_literal_shape`
(`src/ir_gen.rs`) rejects a nested fill with a message that still says “the fill
grammar changes in LDP-0003 Phase 3”, which has shipped; the jagged path has no
equivalent guard and reaches code generation with an inconsistent shape. The
fill syntax decided on 2026-11-20 (see
[Fill syntax](#fill-syntax-decided-pending-implementation)) makes a fill a
declaration clause rather than a value, so a fill inside an element list stops
being expressible at all: the jagged run-time crash and both misleading messages
become unreachable. The fix is therefore removal, not repair — delete the fill
alternatives from `array_literal`, the `ArrayLiteral` fill fields, and the two
IR-generation guards, and keep one test per old shape asserting that the parser
rejects a nested fill.

Effort: Small.

### General language points from this work (tracked in `TODO.md`)

- **[T-044]** ✅ enum payloads now use a byte-sized tagged-union slot, read through
  the active variant's layout; array-typed variant fields are accepted and the
  `text` variant payload failure is fixed. Variant payload fields are word-aligned
  (an internal ABI detail), so a sub-word field keeps its value, and a fill clause
  accepts a variant value without an `as` conversion.
- **[T-045]** ✅ each module's semantic errors and warnings are collected in
  the compilation-order loop and reported against that module's own path, so
  the array rules (escape, freeze, units, element types) are enforced in
  `use`d modules (Phase 11.13, decision D6).
- **[T-046]** ✅ `#unit of` now resolves an expression operand, so the proposal's
  **P1.10** (`#unit of determinant(m)`) and **M1.01** (`#unit of (a dot b)`)
  spellings work. P1.10 is pinned by
  `p1_10_determinant_unit_is_static_for_a_fill`.
- **[T-047]** reciprocal unit spellings cannot be written (`<1/K>`).
- **[T-048]** ✅ nested field assignment targets are supported: an owning
  array element, a whole field, a nested `inline` field, a nested `text` field,
  and `grow`/`shrink` all rebuild the root value.
- **[T-049]** the module API is not enforced at call sites, which is why the
  C/Lale split is enforced through `use` only.

## Open points (proposal verification, 2026-11-22)

Found while checking the implementation against LDP-0003 itself (not this plan).
V-1–V-4 are correctness or safety failures; V-5–V-9 are diagnostics,
test-coverage, and documentation items. Each has a reproduction and a proposed
fix, so the acceptance matrix and the code can be brought back into agreement.

**Status (2026-11-22):** V-1–V-12 are fixed, and [T-050] / [T-051] are
closed. Two further defects surfaced while writing the missing matrix tests and
are recorded below as V-10 and V-11, both fixed.

### V-1 — A byte-size overflow panics instead of failing cleanly (Z4.03)

`unsafe decl m as 2D array of i64 of 2000000000 by 2000000000 elements` (and the
`filled with 0` form) exits **101** with
`internal error: entered unreachable code: alignment 8 is always valid` at
`src/interpreter.rs:208`. The element product fits `u64`, but `× 8` does not; the
resulting huge `usize` makes `Layout::from_size_align` fail, and the code treats
every `Layout` error as an impossible alignment error. Z4.03 requires a clean
failure before allocation.

_Fix:_ compute the byte size with checked multiplication before the allocation,
and make `AllocLog::alloc_log` / `dealloc_log` report an oversized `Layout` as a
clean runtime failure instead of `unreachable!`.

_Status:_ **fixed.** Every byte-size product uses `checked_mul`, and an
unrepresentable `Layout` aborts with the runtime error path. Z4.03 now fails
before allocating on both the `unsafe decl` and the `filled with` form.

### V-2 — Zero-before-product is not implemented (Z4.04)

`var m as 3D array of i64 of 4294967296 by 4294967296 by 0 elements` is rejected
with “the product of the extents … overflows u64”, and
`unsafe decl m as 3D array of i64 of n by n by 0 elements` aborts at run time
with `integer overflow in unsigned multiplication`. Z4.04 requires both to be
accepted: any zero extent must be seen before the earlier nonzero extents are
multiplied. The count must be 0 with a null `ptr` and no allocation.

_Cause:_ `emit_product` (`src/ir_gen.rs:6320`) and `descriptor_constant`
(`:7093`) multiply left-to-right. _Fix:_ scan all extents for zero first, in both
the static fold and the emitted IR.

_Status:_ **fixed.** `emit_product` branches on any-zero before multiplying,
`descriptor_constant` and the literal folds short-circuit, and
`try_load_dynamic_array_count` uses the same zero-aware product. Z4.01 and Z4.04
pass with the static and the run-time shape.

### V-3 — `unsafe decl` accepts owning element types (D1.02)

`unsafe decl xs as array of text of 10 elements` compiles and reports
`.elements == 10`. §2.1.2 restricts `unsafe decl` to **cleanup-free** element
types; an uninitialised `text`, nested array, `binary`, optional, or struct with
one of these would later be destructed from garbage bytes.

_Cause:_ `visit_unsafe_decl` (`src/semantic_analysis/analyzer.rs:5864`) checks
the extent count but not the element type. _Fix:_ reject when the element type
needs destruction, using the same predicate as array destruction.

_Status:_ **fixed.** `visit_unsafe_decl` now rejects an owning element type with a
message naming the cleanup-free rule; a struct with an owning field is rejected
too, while `array of i32` still works.

### V-4 — Jagged extent clauses bind to the inner array (D1.03)

`var m as array of array of i32 of 3 elements filled with [1, 2]` is rejected
with “a `var` without an initialiser …”, and
`unsafe decl xs as array of array of i32 of 3 elements` is rejected for the same
reason. D1.03 expects the first form to be accepted with a deep copy per
element.

_Cause:_ `array_element_type` includes `array_type_core`, so the inner array
greedily consumes `extent_clause` (`src/grammar/lale.pest:249-258`); the outer
jagged array never receives its extent, and the fill clause is not lowered.
_Fix:_ make the nested element type extent-free; the outermost array owns the
clause.

_Status:_ **fixed.** A nested array uses `nested_array_type`, which has no extent
clause, so `array of array of i32 of 3 elements` gives the extent to the outer
array. D1.03 passes for ranks 2 and 3, including the per-element deep copy (see
V-11).

### V-5 — A zero-row rectangular partial-index diagnostic loses the shape (Z2.04)

`var m as 2D array of i32 of 0 by 5 elements; m[1]` aborts with
`index=1, elements=0`; Z2.04 requires `index=[1], dimensions=[0, 5]`. The abort is
correct, but the diagnostic loses the rectangular shape. _Fix:_ carry the
dimension list into the bounds check for rectangular partial indices.

_Status:_ **fixed.** The partial-index path loads every extent once and reports
`index=[…], dimensions=[…]`; rank 1 keeps `index=N, elements=M`, and a
rank-N full index reports the list form required by §2.1.4 (C2-1 restated
Z2.03 in that form).

### V-6 — `grow xs by 3` reports an internal IR error

`grow xs by 3` (no value and no fill clause) reaches IR generation and reports
`ConstInt: unsupported type DynamicArray …`; §2.1.8 says there is no
amount-without-value form. _Fix:_ when the value form is used, require an array
or optional-array value; a scalar literal must be a semantic error naming
`grow xs by 3 elements filled with …`.

_Status:_ **fixed.** A non-array value in the value form is a semantic error; a
literal or `nothing` still takes its type from the grow's context.

### V-7 — `debug` of array literals (Z1.02)

`debug []` prints `DEBUG: [] = null as unknown`; `debug [0]` is rejected with
“not implemented yet; bind it to a variable first”. Bound variables produce the
correct JSON. Z1.02 names the literal forms. Decide whether 1.0.0 supports them
or the row is restated with bound variables; if supported, give the empty
literal a type context and lower it like a bound array.

_Status:_ **resolved by restating the row.** An array literal has no element type
of its own, and this language may not invent a default one. `debug` now reports
“needs a typed array operand” for both spellings, and Z1.02 uses the shared bound
fixtures (`e` and `one`). The same diagnostic covers the output statements:
`write [0]`, `warn [0]`, and `log [0]` were internal compiler errors (and
`write []` printed a null descriptor field); they now report the typed-operand
message too.

### V-8 — Non-constant global initialisers are accepted (§2.1.6)

_Status:_ **fixed (2026-11-22).** A module-level `var` now needs a compile-time
constant initialiser. The semantic analyzer folds literals, uniform fills,
scalar conversions, struct and enum-variant constructors, and tracked scalar
constants, and rejects a whole-value call, an element call, a nested element
call, a scalar call, and a `text` call with the §2.1.6 diagnostic. About 240
fixtures were migrated in one increment: a non-constant global declares a
constant default and assigns the original expression immediately after the
declaration, or the fixture wraps the code in a function when the declaration
itself is what the test inspects. Tests live in
`tests/runtime/static_folding_tests.rs`.

The two array forms that the first pass rejected now fold as well:

- **A seed copy** (`var copy as array of T = seed`) reuses the seed's static
  initialiser. The analyzer admits it only when the seed is never reassigned,
  grown, shrunk, element-written, aliased (`ref to` / `pointer to` / a `ref`
  argument / reading `.ptr`), or exported anywhere in the module; the check is
  deferred to the end of the module so a write in a later function still counts.
- **An array of enum variants** folds through a new `Constant::Variant` in the
  IR constant model (plus the printer, parser, and interpreter materialiser).
  It names the variant's struct type and copies the discriminant and payload
  fields by name, so the static words match the runtime constructor's layout.
  A uniform fill of a variant (`of 10 elements filled with Point`) folds through
  the same path; the typed element position supplies the enum type, so the
  `as Enum` conversion is optional in a fill.

A latent bug surfaced on the way: an element or field write stored the written
value as the root variable's constant (`seed[1] = 9` made the array `seed` look
like `Int(9)`). Only a whole-variable assignment updates the constant now.

### V-9 — Bounds-check and status documentation is stale

_Status:_ **fixed (2026-11-22).** `ARCHITECTURE.md §5.12` states that bounds
checking is always on, in debug and release builds alike. LDP-0003 §4.1 is
labelled as the historical gap list and §8.1.1 records 1.0.0 completion; the
plan's Phase 8 heading reads “(implemented)”. Tracked as **[T-051]** in
`TODO.md`.

### V-10 — Growing a zero-extent dimension by a nonzero block aborted (Z3.04)

`grow dimension 2 of m by [[1, 2], [3, 4], [5, 6]]` on a `3 by 0` matrix aborted
with `Add: operand type mismatch. Got Some("Null") + Some("Int(0)")`. The
survivor copy loop ran once per row and computed `ptr + 0` from the origin's
null payload: `block_old` (the elements per block) was zero, so the loop body had
no work but still formed the address. The same shape applied to dimension 1 of a
`0 by 5` matrix.

_Fix:_ `emit_block_element_copy` and `emit_block_element_destroy` skip the loop
when the per-block element count is zero. Z3.04 and the `0 by 5` dimension-1
case now copy the added block; the guarded zero-slot paths are unchanged.

### V-11 — A function-local jagged fill destroyed a descriptor value (D1.03)

`var m as array of array of i32 of 3 elements filled with [1, 2]` inside a
function aborted at scope exit with
`Destroy: dynamic-array value must be a descriptor pointer, got Struct("array<i32>", …)`.
The rank-N fill released its seed with a raw `Destroy`, but an array element's
seed is a descriptor **value**; the destructor takes an address. A module-scope
declaration was unaffected because it lowers to static data.

_Fix:_ both fill paths release the seed through `release_owned_temp`, which
materialises a descriptor value in a slot first. D1.03 passes in a function, and
the heap-leak detector reports no leak.

### V-12 — `debug` rejects array rvalues and stored field arrays

`write` renders every typed array operand: a call result (`write make()`) and a
stored field (`write b.xs`) both print their bracketed values. `debug` rejected
the same operands with “`debug` of a dynamic-array value is not implemented yet;
bind it to a variable first (design: LDP-0003 Phase 3)”. Phase 3 is complete, so
the wording was stale, and the `generate_debug` array branch already handles a
descriptor value.

_Fix:_ the rvalue guard is gone when the operand has a known array type, and
`generate_debug` resolves `dynamic_array_storage` the way `write` does, so a
stored field array renders too. A call result is released as a statement
temporary. Covered by `debug_renders_field_and_rvalue_arrays` in
`tests/runtime/dynamic_array_tests.rs`.

### Coverage (2026-11-22)

This is a snapshot of the 2026-11-22 verification pass; the authoritative
current counts are under the annex's _Current counts_.

The matrix rows that had no dedicated test now have one: Z1.01 (the remaining
properties), Z1.05, Z1.08, Z2.01, Z2.02, Z2.05, Z2.11, M1.07, M1.13, M1.14,
P1.03, and P1.04, plus Z1.06's capacity-preservation half. The Z-group tests live
in `tests/runtime/ldp0003_zero_extent_tests.rs`, Z1.06 in
`tests/runtime/grow_shrink_tests.rs`, and the M1/P1 rows in
`tests/runtime/array_operator_tests.rs`. The suite is 3,989 tests in the `lale`
package (3,990 with `lale-lsp`).

### Constant-initialiser folder extension (2026-11-22)

Every form that `lale.md` listed as “constant in principle but not folded” now
folds into static data, with the gate and the IR folder kept in lockstep:

- **Bit-oriented and textual operators.** Shifts, `bitwise and`/`or`/`xor`,
  `invert`, floating-point `^`, and text `~` go through the shared
  `const_eval` core (`fold_shift`, `fold_bitwise`, `fold_bit_not`, `fold_pow`,
  `fold_concat`, dispatched by `operator_fold`), so the analyzer and the IR
  folder cannot diverge. The IR folder now takes the declared type as a hint
  (`eval_const_typed`), so nested bare-literal arithmetic folds too.
- **`size of`.** Mirrors `generate_size_of`: a pure text literal's byte length,
  a constant `text`/`binary` value's byte length, a constant array's
  `count × element size`, and any other typed value's storage size from the
  module's ABI layout — a struct, enum, or optional included. The operand must
  have a type: a bare array literal or numeric literal is a compile-time error,
  matching what `write` and `debug` already do (Z1.02). Fixing the layout also
  fixed a wrong-answer bug: the old scalar table fell back to 8 bytes, so
  `size of` a 12-byte struct reported 8.
- **Index and member reads.** An element, a row, and a struct field of an
  element read out of a constant array fold (`Constant::Array` / `Constant::
Struct`/`Variant` descent). Out-of-range indices and arrays mutated anywhere in
  the module are rejected by a deferred check, like an array seed.
- **`value of` over a constant optional.** `Constant::Optional` was added to the
  IR model (printer/parser/materialiser), which also made optional globals
  static — `var o as i32? = 5 as i32?` used to emit `const i32? 5` and abort.
  An optional array literal now folds as `optional some [ … ]` instead of being
  constructed at load time, and `value of` unwraps a _present_ optional whose
  payload is foldable — a scalar, `text`, `binary`, an array, or a struct/enum.
  An absent optional is rejected: unwrapping it would abort at run time.

**§2.1.6 status: complete.** The rule is enforced, every admitted initialiser is
emitted as static data (module load allocates nothing), and every
constant-in-principle form the clause covers — arrays included — folds. Two
exclusions remain, both general (non-array) limitations: an integer `^` ([T-005])
and a member read rooted at a struct/enum global ([T-052]).

An integer `^` deliberately stays on the runtime path: the interpreter converts
both operands to `f64` while `Pow` keeps the integer result type, so a folded
integer would disagree with the program. Fixing that is a language change, not a
folder extension.

Tests live in `tests/runtime/static_folding_tests.rs`
(`bitwise_shift_power_and_concat_globals_fold`,
`size_of_constant_initialisers_fold`, `size_of_aggregates_uses_the_abi_layout`,
`constant_array_reads_fold`, `rejected_constant_array_reads`,
`constant_optionals_fold_and_unwrap`, `optional_aggregate_unwrap_folds`,
`value_of_absent_constant_is_rejected`,
`value_of_absent_optional_aggregate_is_rejected`,
`value_of_reassigned_constant_is_rejected`,
`optional_array_literal_folds_to_static_data`,
`loop_body_declaration_may_compute_per_iteration`) and in
`tests/runtime/ldp0003_zero_extent_tests.rs`
(`z1_02_size_of_needs_a_typed_operand`).

### Second-pass findings (2026-11-22)

A fresh pass over all 89 rows found one further MEDIUM item and four
wording/status issues. All are resolved: M-1 and V-12 in code, L-2…L-5 and D-1
by restating the rows and the plan text.

- ✅ **M-1 (MEDIUM) — Array source properties were not validated in every
  context.** `write m.capacity` on a rectangular array and `f(m.capacity)`
  reached IR generation and aborted with an internal compiler error;
  `.rank`/`.ptr`/`.capacity` on a non-array were a runtime `ExtractField` failure
  in those positions and a misleading “initializer has type 'unknown'” in a typed
  binding. The rank/kind check lived in member typing rather than in the member
  visitor, so contexts that never asked for the type skipped it. The rules now
  live in `visit_member_access`: the rank rule and unknown array members are
  reported there once, a scalar operand is a semantic error for all five
  properties, and all five names stay usable as declared field names — the
  property is type-directed, so a field called `elements` or `dimensions` is
  ordinary storage and only an array operand reads the property (the earlier
  reservation was removed; see H-1). Covered by
  `test_array_capacity_on_rectangular_rejected_in_every_context`,
  `test_array_properties_on_a_scalar_rejected`,
  `test_unknown_array_member_reported_in_a_write_operand`,
  `test_struct_fields_named_rank_and_capacity_are_allowed`, and
  `test_elements_and_dimensions_fields_are_allowed`.
- ✅ **L-2 — Z3.05's row is not a mismatch.** The row now states a 2×2 value
  for a dimension that is 2, and the genuinely mismatched `3 by 0` case is its
  own compile-time check (`z3_05_static_value_form_mismatch_is_a_compile_error`).
- ✅ **L-3 — Z1.09 uses literal equality** (`[] == []`), which the literal-type
  rule rejects; the row was restated over bound fixtures so the intent passes.
- ✅ **L-4 — Z1.07's required substring `elements=3`** was not produced; the row
  now accepts the message “cannot shrink by 4; the array has 3 elements”.
- ✅ **L-5 — M1.04/05/13/14 were spelled as calls** (`dot(a, b)`) while the
  language uses infix `dot`/`cross`; the rows were restated in infix form.
- ✅ **D-1 (docs) — stale plan text.** The “Compound assignment to a whole
  sub-array” entry no longer says all array operators are rejected; Phase 6a
  implemented element-wise arithmetic.

## Phase 8 — The fill clause (implemented)

**Status:** syntax decided 2026-11-20; the specification is updated and the change is
**implemented through 8e**. The rectangular shape-only leak found during migration is
fixed: `resize_initializer` compared the value's inner type against the **target's**
spelling, so for a rectangular grow (whose initialiser is a rank-(r-1) slice) the
optional was never unwrapped and its has-value flag was stored where `ptr` belongs.
It now compares against the initialiser's own type, and the shape-only path releases
the seed. 8g is complete: build, the full test suite, clippy, fmt, doctests,
`lale-validate`, and `complex.lale` byte-identical plain and under `--roundtrip`.

**Goal:** replace the bracketed fill _value_ with a declaration _clause_, and
remove the explicit-count growth form, so that a count is written exactly once
and a fill can never appear in expression position.

### 8.0 The surface

| Situation                       | Form                                                        |
| ------------------------------- | ----------------------------------------------------------- |
| list, declaration               | `var ys as array of i32 = [1, 2, 3]`                        |
| uniform fill, declaration       | `var xs as array of i32 of 10 elements filled with 0`       |
| uniform fill, rank N            | `var g as 2D array of f64 of 3 by 4 elements filled with 0` |
| with a unit                     | `var p as array of f64 of 10 elements filled with 0 in <m>` |
| growth, value carries the count | `grow xs by [7, 8]`                                         |
| growth, uniform fill            | `grow xs by 3 elements filled with 0`                       |
| growth, rectangular extent      | `grow dimension 1 of m by 2 elements filled with 1`         |

**Removed.**

- `[fill N elements with v]` and `[fill with v]`
- the explicit-count growth form `grow xs by N = <value>`

A fill is never an expression, so `xs = [fill …]`, `take(fill …)` and
`return fill …` are not expressible; bind a temporary instead.

**Rules.**

- The count lives in the value when the value can carry it, and in the clause
  otherwise — the principle of §2.1.11, with "a list carries its count"
  replacing "a fill carries its count".
- In `grow`, the number before `elements` is the **extent**: the number of
  values created is that extent times the product of the other extents.
- `unsafe decl` with `filled with` is rejected.
- A **statically** zero extent with `filled with` is rejected: nothing can be
  initialised.
- A **runtime** count of zero yields the empty array and does not evaluate the
  value.
- The rectangular shape-only rule stands: a resize whose added slice is empty
  ignores the fill and changes only the shape. The asymmetry with the previous
  rule is deliberate — a declaration exists to initialise, so a dead fill is a
  mistake; a resize exists to change the shape, so it stands alone.
- Evaluation order: the count and the value are evaluated before the destination
  is destroyed or moved. The hazard case is a self-referential one, for example
  `grow xs by (xs.elements as u64) elements filled with xs[1]`.
- `by` is type-directed: a `u64 in <elements>` is an amount, an array is a
  value. There is no amount-without-value form, so `grow xs by 3` is an error.
- The parser's own error is the migration message for `[fill …]` in 1.0.0
  (decided 2026-11-20); no dedicated diagnostic is built.

### 8a — Grammar (`src/grammar/lale.pest`)

- Delete both fill alternatives from `array_literal` (lines 186–187).
  `array_literal` becomes a list of expressions only.
- Extend `extent_clause` (line 275) with an optional value:
  `of <extent> (by <extent>)* elements ("filled" "with" <expression>)?`.
- Rewrite `grow_stmt` (lines 802–807) to
  `grow (dimension d of)? target by (fill_clause | expression)`, with
  `fill_clause = <extent> (by <extent>)* elements "filled" "with" <expression>`.
  The `= <expression>` alternative is removed.
- Contextual words: `elements`, `filled`, `by`, `dimension`. `fill` leaves the
  grammar entirely, so it stops being contextual at all and stays an ordinary
  identifier by default.
- Ordered choice: `fill_clause` before `expression`, with `!identifier_continue`
  after `filled` so that `filledX` remains a distinct identifier.

### 8b — AST (`src/ast/`)

- Keep `ArrayLiteral.fill` / `fill_count` as the **lowered** representation: the
  builder constructs one from the declaration clause or the growth clause exactly
  as it did from `[fill …]`. IR generation and the interpreter then need no
  change, which is the whole point of lowering at the builder.
- The expression grammar no longer produces those fields; only the two clause
  positions do.
- `GrowStmt` keeps a single initialiser `Expr` — the lowered `ArrayLiteral`, with
  either elements or a fill.

### 8c — Semantic analysis

- `unsafe decl` + `filled with` → compile error, naming `var` as the fix.
- A statically zero extent + `filled with` → compile error ("nothing to fill").
- An extent clause combined with a value list (`of 5 elements = [1, 2, 3]`) →
  compile error: the count would be stated twice (§2.1.10). An extent clause is
  followed by `filled with <value>` or by nothing (zero product, `unsafe decl`).
- `grow … by <amount>` with no value and no clause → compile error ("a grow by an
  amount needs a value").
- The rank and extent-count checks of §2.1.12 are unchanged.
- The runtime rules (zero count, `nothing`, evaluation order) are already
  implemented and unchanged: only the surface that reaches them changes.

### 8d — IR generation

- **New: rank-N uniform fill.** `initialize_dynamic_array_fill` is rank-1 only
  today and rejects a higher rank with "fill initialises a rank-1 array; a
  multi-dimensional array needs a nested list". `of 3 by 4 elements filled with
v` therefore needs a new path: compute the product of the extents
  (zero-checked before the product, as §2.1.7 requires), allocate one compact
  block, replicate the value row-major with a deep copy per element, and write
  the rank-N descriptor. This is the only genuinely new runtime work in the
  phase.
- Delete the two stale guards: the `[fill with …]` rejection in
  `initialize_dynamic_array_from_literal` (`ir_gen.rs:14885`) and the Phase 3
  message in `rectangular_literal_shape` (`ir_gen.rs:15221`). Nested fills are now
  unexpressible, so both are unreachable — this is also the close-out of **A-8**.

### 8e — Migration

| Group                   | Count | Change                                                            |
| ----------------------- | ----- | ----------------------------------------------------------------- |
| `[fill …]` declarations | 8     | `= [fill N elements with v]` → `of N elements filled with v`      |
| `grow … = …`            | 63    | `grow xs by N = v` → `grow xs by v`                               |
| count-mismatch tests    | 3     | delete: the error class no longer exists (`grow_shrink_tests.rs`) |
| error-message tests     | 1     | `[fill with …]` rejection message becomes a parse error           |

Sites: `tests/runtime/{static_folding,dynamic_array,array_bounds_checking,grow_shrink}_tests.rs`,
`tests/runtime/optional_array_tests.rs`, `tests/runtime/array_operator_tests.rs`,
`tests/types/optional_type_tests.rs`, `tests/tooling/test_suite_tests.rs`,
`examples/complex.lale`.

### 8f — Documentation

- `doc/lale.md` (7 sites, plus the whole fill subsection),
  `doc/ARCHITECTURE.md` (3 sites).
- One addition from the retired `array_type.md` is present: the "array, not
  list" vocabulary note is in `lale.md`'s array chapter (Python's `list` is
  heterogeneous and boxed; Julia's `Array{T,1}` is the analogue;
  `vec2`/`vec3`/`vec4` already occupy "vector"; `inline array` is a C array
  member).

### 8g — Verification

`cargo build --workspace`; `cargo nextest run --workspace`;
`cargo clippy --workspace --all-targets -- -D warnings`; `cargo fmt --check`;
`cargo test --workspace --doc`; `cargo run --bin lale-validate`;
`examples/complex.lale` plain and `--roundtrip` must stay byte-identical (the
migration changes no output); LDP-0003 §7 rows listed in 8e must pass in their
new form.

**Effort.** ~4–5 days: grammar 0.5, AST/lowering 0.5, semantic checks 1,
IR cleanup 0.25, migration 1, tests 1, docs 0.5.

## Phase 9 — The “count never changes” stack lowering (optimisation) (implemented)

**Goal.** Implement §6.1.3: when a function-local array's element count is
provably constant and its data pointer cannot escape the frame, place the
element buffer in a fixed-size **frame slot** and keep the descriptor
(`{ ptr = slot address, rank, count, capacity = count }`) pointing at it. The
observable value is identical to the heap form; only the storage changes. The
lowering is **best-effort and never a semantic promise**: a missed case simply
keeps the array on the heap.

**Preconditions.** The array lifecycle (Phases 3–4) and the fill clause
(Phase 8) are complete, and the existing `is_reassigned` / `is_shared` tracking
(`ARCHITECTURE.md §4.5.7a`, §4.5.8) is the starting fact set.

**When the lowering applies.**

- The binding is function-local — never a module-level array (its buffer is
  already static, §2.1.6) and never a `use`d module's global.
- The initialiser fixes the count at compile time: a literal, a static fill, or
  a `.dimensions` binding. A copy from another array (`var b as array of T = a`)
  keeps the heap in this increment, and a declaration inside a loop body, in a
  test case, or of an optional or reference type is not eligible.
- Every element has a fixed positive size (`ir_type_size` is known).
- The variable is never resized (`grow` / `shrink`), never whole-variable
  reassigned, and never a `ref` / view target that can outlive the frame. An
  element write to the lowered array itself (`a[i] = v`, compound element
  writes) leaves the count unchanged and keeps the slot.
- The narrow escape check passes: the data pointer is not passed to FFI, not
  derived into a raw pointer, not exposed through an `inline` field, not stored
  in a global or suite variable, and not moved out of the frame. A returned
  local array disables the lowering: the current return path **moves** a
  local's payload, so the “return materialises a heap copy” assumption in
  §6.1.3 must not be relied on until the return path is reconciled.

**Work items.**

1. **Analysis.** Add a “count is provably constant” fact to the per-variable
   record, reusing `is_reassigned` / `is_shared`. A runtime-count initialiser,
   `grow`, `shrink`, whole-array assignment, storing the array into a field or
   element (an escape), or any aliasing de-optimises to the heap form.
2. **Escape scan.** Implement the narrow check above. If the compiler cannot
   decide, keep the heap. Do not widen it into a general provenance/lifetime
   analysis (that is deferred, §6.2).
3. **IR generation.** Emit a frame `alloca` of `N × sizeof(T)` for the buffer and
   build the descriptor against its address. Mark the payload as **stack
   storage** (the existing `Storage` provenance already has a stack case) so
   `Destroy` frees no heap buffer but still destroys owning elements. A zero
   count keeps the null-pointer shape and needs no slot.
4. **Interpreter.** A frame slot is allocated through the existing `Alloca`
   path (`Storage::Stack`), so it is excluded from heap-leak reports and
   reclaimed by the frame cleanup. `release_buffer` skips a `Storage::Stack`
   payload while the element destructors still run; the descriptor's `Destroy`
   clears the `ptr` word instead of freeing the slot.
5. **AOT-readiness.** Keep the lowering in the IR (alloca + descriptor), not in
   an interpreter-only path, so a future backend reuses it. If the existing
   `Alloca` + descriptor construction suffices, add no new instruction.
6. **Tests.**
   - A non-escaping literal/fill local lowers: the IR shows a frame slot and no
     `__lale_malloc_u64` for the payload; element reads, writes, `size of`, and
     owning-element destruction are unchanged; no heap free for the payload.
     Element writes to the lowered array itself (`a[i] = v`) keep the slot.
   - Each de-optimisation route keeps the heap: `grow`, `shrink`, whole-variable
     reassignment, a runtime count, `.ptr` passed to FFI, `pointer to`, `ref to`,
     a `ref` argument, an `inline` field, a return, a loop-body declaration, and
     a global/suite store. A copy binding also keeps the heap.
   - A `.dimensions` temporary (a constant `rank`-element array) lowers too.
   - `--roundtrip` preserves the lowered form and the output.
   - An `--alloc-fail-at` sweep shows the stack-lowered payload adds no step to
     the allocation count.
7. **Documentation.** `ARCHITECTURE.md` (the array ownership/lowering section)
   states the stack-vs-heap rule and the escape check; `lale.md` states in one
   sentence that the optimisation is invisible and never a guarantee. Update
   this plan's Documentation coverage and Verification table.

**Exit criteria.** The lowering applies to the positive fixtures and never
changes observable behavior; every de-optimisation fixture keeps the heap form;
owning elements are destructed exactly once; the full suite, clippy, doctests,
and the example hash are unchanged.

**Result (implemented 2026-12-20).** The semantic analyzer records the flag as
`variables.stack_lowerable` (SQLite) and clears it on every resize,
whole-variable write, or escaping use (element writes to the lowered array
itself leave the count unchanged and keep the slot); IR generation re-checks
eligibility and folds the count itself
(`stack_lowering_plan`), failing closed to the heap on any doubt. A lowered
local emits `alloca [N x T]` named `stack_payload`, bitcasts it to the
`ptr` word, and skips `__lale_malloc_u64`; a zero count keeps the null-pointer
shape. The interpreter's `release_buffer` skips `Storage::Stack` regions, so the
frame cleanup reclaims the slot and owning-element destructors run exactly once;
the partial-copy cleanup destroys copied elements without freeing a stack slot.
A fill whose seed owns heap data is materialised once before the copy loop, so
the per-slot `text` copies read a stable pointer and no temporary string leaks.
Tests live in `tests/runtime/stack_lowering_tests.rs`; `ARCHITECTURE.md` §4.12
records the contract and `lale.md` states the optimisation is invisible and
never a guarantee.

**Effort.** Medium (~3–5 days): analysis and escape scan 1–1.5, IR/interpreter 1,
tests 1, docs 0.5.

## Phase 10 — Compiler OOM robustness (no size cap) (implemented)

**Goal.** When a compiler allocation cannot be served — notably while folding a
large module-level initialiser — print a clear, fixed out-of-memory message and
exit with a defined non-zero status instead of Rust's default allocator abort.
The language keeps **no fold-size limit**: §2.1.6 is unchanged, and no conforming
initialiser becomes illegal.

**Preconditions.** Phase 3 (static folding) provides the fold context; the
allocator hook is compiler-wide. No array semantics depend on this phase.

**Work items.**

1. **Allocator hook.** Install a global allocator wrapper over `System`. On a
   null allocation from `alloc`, `alloc_zeroed`, or `realloc`, write a fixed
   message (for example, “out of memory while compiling; the compiler cannot
   continue”) to stderr without allocating, and terminate with a defined status.
   Do not panic or unwind from the allocator.
2. **Phase context.** Set a thread-local context at the fold entry (and other
   large-allocation sites) so the message can name the phase, for example
   “while folding a module-level initialiser”. Keep the hook allocation-free.
3. **No language cap.** Do not add a size limit, a warning threshold, or a
   fallback to load-time construction. The rule remains §2.1.6. A future
   proposal-backed limit would be a separate decision.
4. **Test hook.** Add a test-only, hidden failure injection (the compiler's
   analogue of `--alloc-fail-at`, for example an environment variable) that
   fails the _n_-th allocation. A subprocess test asserts the message, the phase
   label, and the exit status; a second test exercises a non-folding allocation.
5. **Documentation.** `ARCHITECTURE.md` records the compiler OOM contract and
   its limits (an OS `SIGKILL` cannot be intercepted; compilation is not
   resumed). Update this plan's Verification and traceability table.

**Non-goals.** Recoverable compilation (no `try_reserve` audit of the folding
path), a located `file:line` diagnostic, and any language-level size cap. A full
fallible-allocation path is a separate decision.

**Exit criteria.** A forced allocation failure produces the message and the
defined status, never a raw allocator abort where `malloc` returns null; the
phase label is present for a fold failure; the language still accepts the
1,048,577-element fixture; the full suite, clippy, doctests, and the example hash
are unchanged.

**Effort.** Small (~0.5–1 day): allocator hook 0.25, context 0.25, tests 0.25,
docs 0.25.

**Depends on.** Phase 3 for the fold context; the hook itself is independent.

**Status (2026-11-27).** Implemented. `src/compiler_oom.rs` owns the
allocation-free reporter, the phase guard, and the two hidden injection
variables; `src/main.rs` installs the global allocator wrapper over `System`;
`dynamic_array_constant` and `constant_aggregate` enter the fold/read phase.
`tests/tooling/compiler_oom_tests.rs` pins the phase message, the generic
message, exit status `1`, and the unaffected normal run. `ARCHITECTURE.md`
§4.11 records the contract and its limits. No size cap was added; a
1,048,577-element module-level fill still folds.

## Phase 11 — Review follow-up (1.0.0)

**Goal.** Close the findings of the three 2026-11-27 reviews — the self-review
(R1–R12) and the two external reviews (E1–E7) — plus their process
recommendations, so the release gate in the
[review synthesis](LDP-0003-review-synthesis-2026-11-27.md) §9 can be met.
Every item is classified as **direct** (no policy choice; implement as
specified) or **decision** (the project owner chooses a direction first; the
register below states the options and a recommendation). The P3 items
(R7–R12) are scheduled for completeness; §9 requires only P0 and P1 for
sign-off.

Nothing here reopens the design. The P0 items fix existing behaviour, enforce a
rule the proposal already states, or correct the proposal's own text. The
review's finding IDs are defined in synthesis §3 and §8.

**Preconditions.** Phases 1–8 and 10 are the baseline. T-054, T-055, and T-045
are scheduled in this phase (11.12, 11.13) and are fixed there. Three items are
routed to `TODO.md` and are not duplicated here: R4 ([T-056]), R10 ([T-058]),
and the ABI-stability promise ([T-057]); all three are resolved.

**Work items.**

| #     | Item                                   | Kind                 | Work and files                                                                                                                                                                                                                                                                                              | Verification                                                                                                                                        |
| ----- | -------------------------------------- | -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| 11.1  | R1 — `ref` parameter binds a temporary | Decision D1          | **Decided (a).** Require an addressable storage place in the call check via `is_addressable_storage_expr` (the `ref to` origin test); a `ref` parameter itself is addressable, so forwarding stays legal. Located diagnostic naming the argument. Applies to every type, not only arrays.                   | Negative: call result, array literal, `value of`, other temporaries; positive: local, field, element, forwarded `ref`, string literal, `copy of x`. |
| 11.2  | R2 — per-function analyzer state       | Direct               | Save and restore around `visit_fn_def`: `ref_params`, `frozen_roots`, `frozen_paths`, `optional_vars_in_scope`, `checked_optional_vars`, `local_owned_vars`, `flow` and its stacks. Follow the `array_var_extents` pattern (`analyzer.rs` ~7976–8066).                                                      | The four R2 reproductions, each with the function before and after the module statement.                                                            |
| 11.3  | R3a — non-integer index                | Direct               | Type-check the index in `visit_array_index` (integer only) and report a located diagnostic; the IR `index_value_as_i64` guard stays as an internal invariant.                                                                                                                                               | `f64`, `bool`, `text`, `pointer` indices rejected with `file:line:col`; integer fixtures unchanged.                                                 |
| 11.4  | R3b — index width                      | Decision D2          | **Decided (a) any integer type.** The existing check already accepted every integer width; §2.1.4 and `lale.md` now state the rule and the non-integer diagnostic, with a regression test. No example migration.                                                                                            | Per rule: `i32`/`u32`/`i64` accepted or rejected; literal `0` and negative; example hash.                                                           |
| 11.5  | R5 — static-zero `grow` fill           | Decision D3          | **Decided (a).** `visit_grow` rejects a statically zero count in both the plain and the `dimension d` forms with a located “nothing to fill” diagnostic; a runtime zero stays a no-op.                                                                                                                      | Literal 0 rejected in both forms; `0 as u64` and a runtime zero accepted with `eval_count == 0`.                                                    |
| 11.6  | R6 — optional-array `ref` parameter    | Decision D4          | **Decided (a).** `visit_fn_def` rejects `ref xs as array of T?` with a located diagnostic consistent with `ref of array of T?`.                                                                                                                                                                             | Reject test; by-value optional-array parameter tests unchanged.                                                                                     |
| 11.7  | R7 — three unlocated errors            | Direct               | Give the three `Err(String)` paths (`src/ast/builder.rs` `build_var_def` and `reject_fill_clause`) the declaration's location and the ordinary diagnostic prefix.                                                                                                                                           | One test per message asserts `file:line:col`; messages unchanged.                                                                                   |
| 11.8  | R8 — `debug` unit                      | Direct               | Render `.elements` / `.dimensions` with the member's `<elements>` unit; `.rank` stays unitless.                                                                                                                                                                                                             | `debug` assertions for both; `.rank` unit empty; `#unit of` unchanged.                                                                              |
| 11.9  | R9 — inline extent `?`                 | Direct               | Print the declared extent in the shape-mismatch message; amend §3.2.1 to “positive compile-time constant”.                                                                                                                                                                                                  | Message contains `0 elements`; positive-extent tests unchanged.                                                                                     |
| 11.10 | R11 + E7 — documentation               | Direct               | `lale.md`: static-zero grow rule, runtime-zero no-eval, `.rank` type/unit. Proposal: §2.1.3 `.rank`, §2.1.7 self-reference, §3.2.1 positive, §6.2 stack-lowering row (best-effort; implemented). Plan: Phase 8f stale text.                                                                                 | Prettier and markdownlint; grep checklist.                                                                                                          |
| 11.11 | R12 — row → test table                 | Direct               | Add a row-ID → test table for every §7 row to `TODO.md` [T-038]; optionally add a checker that every ID resolves.                                                                                                                                                                                           | Every row ID resolves (M2.07 is deferred with views).                                                                                               |
| 11.12 | E1/E2 — T-054, T-055                   | Decision D5          | **Decided (a) fix.** Struct-field assignment copies a stored owning RHS and releases the overwritten field (two-segment and nested paths). The enum destructors spill the enum value into its slot, load the slot as the active variant, and extract each payload field by its variant field index (T-054). | The TODO tests plus array-of-structs with `text` and nested arrays; leak detector; `--alloc-fail-at`.                                               |
| 11.13 | E3/E6 — T-045                          | Decision D6          | **Decided (a) enforce.** The per-module loop accumulates each module's errors and warnings and prints them against that module's path; compilation fails on any error.                                                                                                                                      | Escape, resize-behind-reference, unit, and element-type rejection in a `use`d module; the C-ABI variant keeps its IR backstop.                      |
| 11.14 | Process — status table                 | Direct               | Add a compact component → status → evidence table near the top of this plan; keep it current at phase close.                                                                                                                                                                                                | Manual review.                                                                                                                                      |
| 11.15 | Process — ownership stress suite       | Direct               | The first review's matrix: array of structs with `text`; array of structs with arrays; optional owning fields; enum → struct → array; nested-field reassignment; repeated grow/shrink; failed nested copy.                                                                                                  | Leak detector; `--alloc-fail-at` sweep; `--roundtrip`.                                                                                              |
| 11.16 | Process — matrix as conformance suite  | Direct               | Make the §7 fixtures the permanent cross-backend suite and say so in the reviewer guide §9.                                                                                                                                                                                                                 | Suite green on the interpreter; the AOT backend runs the same fixtures.                                                                             |
| 11.17 | Process — ABI contract                 | Direct + Decision D8 | `ABI_SPECIFICATION.md` §3.2 states pointer width, alignment, padding, endianness, descriptor layout, and allocator ownership. The cross-version promise is D8 / [T-057].                                                                                                                                    | Document review; offset and `size of` fixtures for the supported hosts.                                                                             |

**Status (2026-11-27).** Implemented directly: 11.2, 11.3, 11.7–11.11, and
11.14–11.17, with regression tests. The ownership stress suite (11.15) also
exposed a real partial-cleanup gap — an owning constructor argument inside an
array literal did not receive the enclosing literal's cleanup frames — which is
now fixed and pinned by `a_failed_nested_copy_releases_what_it_built`.

All nine decisions are taken and implemented (2026-11-27): 11.1 (D1),
11.4 (D2), 11.5 (D3), 11.6 (D4), 11.12 (D5), 11.13 (D6), the proposal metadata
flip (D7), the version-scoped ABI layout (D8), and optional-assignment wrapping
(D9). The two D5 tests and the ownership cases that waited on them are active.
Running the completed suite then found two further defects in the same area,
both fixed and pinned: a field name was resolved by scanning every registered
layout (so `value` on a user struct could pick the synthetic `optional_i32`),
and an enum destructor indexed the flat slot with the variant-relative field
index (a `text` spans three words, so a field after it was misread). The
destructors now load the slot as the active variant struct, as §4.7 documents.
They are recorded as H-10 and H-11 in the annex.

**Decision register.** Each decision names the options, the recommendation, and
what the rejected option would cost. D1–D6 gate code work; D7–D9 gate a release
record or a `TODO.md` item. **All nine were decided on 2026-11-27 and are
implemented**; the chosen option is shown in the last column.

| ID       | Decision                                         | Options                                                                                                     | Recommendation                                                 |
| -------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| D1 (R1)  | May a `ref` parameter bind a temporary?          | (a) require an addressable lvalue; (b) define temporaries as legal and document that writes are discarded   | (a) — (b) contradicts the silent-error policy                  |
| D2 (R3b) | Index integer width                              | (a) any integer type, documented as a subscript conversion; (b) `u64` only, migrate `examples/complex.lale` | (a) — no fixture rewrite; §2.1.4's “`u64`” sentence is amended |
| D3 (R5)  | Static-zero `grow` fill                          | (a) compile error, matching declarations; (b) documented no-op with the asymmetry recorded                  | (a)                                                            |
| D4 (R6)  | `ref` parameter of an optional array             | (a) reject; (b) specify the permitted operations                                                            | (a) — consistent with `ref of array of T?`                     |
| D5 (E5)  | T-054/T-055 before sign-off                      | (a) fix; (b) record explicit 1.0.0 deviations in the proposal                                               | (a)                                                            |
| D6 (E6)  | T-045 vs §8.1.2                                  | (a) enforce dependency-module diagnostics; (b) scope the claim to single-module programs                    | (a)                                                            |
| D7       | Proposal metadata                                | (a) flip `draft` → `accepted` after the P0 gate closes; (b) flip now with an open-implementation note       | (a)                                                            |
| D8       | Descriptor layout stability                      | (a) version-scoped layout, no cross-version promise ([T-057]); (b) promise compatibility from 1.0.0         | (a) — a promise needs a second implementation to test against  |
| D9       | Non-optional RHS to an optional scalar ([T-056]) | (a) wrap; (b) reject; (c) document the current clear                                                        | (a) — consistent with initialisation                           |

**Implemented rulings (2026-11-27).**

- **D1** — `is_addressable_storage_expr` accepts an identifier, a field, an
  element, a forwarded `ref` parameter, a **string literal** (static storage),
  and `copy of x` (the explicit scratch-copy idiom); a call result, an array
  literal, and any other temporary are rejected with a located diagnostic. The
  predicate applies to every parameter type.
- **D2** — every integer width is a subscript; a non-integer subscript is a
  located error. §2.1.4 and `lale.md` state both.
- **D3** — `visit_grow` rejects a statically zero count in both `grow` forms;
  a runtime zero stays a no-op that does not evaluate the fill.
- **D4** — a `ref` parameter declared `array of T?` is rejected.
- **D5** — struct-field assignment copies a stored owning RHS and releases the
  overwritten field. The enum destructors spill the enum value into its word
  slot, load the slot as the active variant struct, and extract each payload
  field by its variant field index; the text pass collects one slot per leaf
  and walks the variant-relative path to it.
- **D6** — each module's semantic errors and warnings are collected in the
  compilation-order loop, printed against that module's own path, and fail
  compilation.
- **D7** — the proposal's front matter reads `status: accepted` with the
  decided date; `implemented` stays `null` because the proposal as a whole
  (the 2.0.0 view layer) is not delivered (LDP-0001 §3.2). A trailing Status
  notes section records the 1.0.0 delivery.
- **D8** — `ABI_SPECIFICATION.md` §3.2's layout invariants are version-scoped.
- **D9** — `coerce_optional_assignment` wraps a non-optional RHS at every
  assignment site (variable, imported global, array element, two-segment field,
  nested field path, `ref` parameter).

**Exit criteria.**

- Every P0 item in synthesis §9 is closed, or explicitly waived by a recorded
  decision with the consequence stated.
- Each code fix has a regression test that fails before it and passes after.
- No normative rule is silently violated: R1, R5, and R6 are implemented, or
  the proposal is amended by a dated decision.
- The ownership stress suite and the module-boundary tests run in CI with the
  leak detector; the acceptance matrix is the permanent conformance suite.
- The status table is current; synthesis §10 points at the closed items.
- `cargo build --workspace`, `cargo clippy --workspace -- -D warnings`,
  `cargo nextest run --workspace`, `cargo test --workspace --doc`,
  `lale-validate`, and the example hash are unchanged, except where a fix
  intentionally changes a message that a test pins.

**Effort.** Medium–Large (~8–12 days): direct items ~4–6, decision-gated items
~4–6 after the decisions are taken. The ownership stress suite is the largest
single item (~1–2 days).

**Depends on.** All met (2026-11-27): decisions D1–D6 and the fixes in
[T-054], [T-055], and [T-045]. Nothing in Phases 1–10 changes.

## Cross-document consistency review (2026-11-27)

**Goal.** After Phase 11 landed, re-read the proposal, this plan, `TODO.md`,
`roadmap.md`, `lale.md`, and `ARCHITECTURE.md` against each other and against
the implementation, and close any remaining contradiction or stale statement.
This is a review of the document set, not a new phase: no design or semantic
rule changed.

**Outcome.** All findings are fixed (2026-11-27); no open item remains from the
review. The fixes did not change the test count.

| #       | Finding                                                                                                                                                                                                                                                                                                                         | Resolution                                                                                                                                                                                                    |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1.1     | `byte` was listed as a valid subscript, accepted by semantic analysis, and then hit an internal compiler error in IR generation (`IrType::Byte` is not an integer index).                                                                                                                                                       | Removed `byte` from `is_integer_type_name`; proposal §2.1.4 and `lale.md` state that `byte` is a raw octet, not a number; `test_array_index_requires_an_integer_type` covers the rejection.                   |
| 1.2     | `ARCHITECTURE.md` §4.5.10 showed `a / b` as an array operator although `/` is rejected and `⊘` is the quotient; the diagnostic did not show a copyable glyph.                                                                                                                                                                   | Table row is now `a + b`, `a - b`, `a ⊘ b`, `a % b`; the `/` diagnostics quote the operands around `⊘` (`a ⊘ b`, `xs ⊘ ys`) and the array-scalar form names `a ⊘ b`; tests assert both.                       |
| 1.3     | The enum destructors indexed the flat enum slot instead of loading the active variant, contradicting `ARCHITECTURE.md` §4.7.                                                                                                                                                                                                    | Fixed as H-11 (annex): the destructors and text pass load the active variant struct and walk the variant-relative field path; `enum_variant_with_two_text_fields_releases_both` and the sibling tests pin it. |
| 2.1–2.3 | Proposal §4.2 still said “planned … apply on approval”, §8.1.1 stopped at Phase 8, and §8.1.3 listed already-done work as open.                                                                                                                                                                                                 | §4.2 is “Specification changes (applied with acceptance)”; §8.1.1 reads through Phase 11; the applied/done §8.1.3 bullets (including the copy-cost warning wording) are marked ✅.                            |
| 2.4–2.5 | Proposal metadata and the view-layer questions needed their decided form.                                                                                                                                                                                                                                                       | `status: accepted`, `implemented: null` with Status notes; §8.1.1 view-layer questions are out of scope for 1.0.0 (2.0.0).                                                                                    |
| 3       | Stale statuses in this plan (Phase 11.1 row, open-points T-045, C4-2/C4-3 residuals, preconditions), `TODO.md` ([T-038] Progress missing Phase 8 and showing Phase 11 as ⬜, T-040/T-044 follow-ups, T-056/T-057 decision text), the reviewer guide (annex index, phase range, test count), and the synthesis (§9 P1/P2, §8.3). | All corrected to the implemented state; the reviewer guide cites 35 zero-extent tests and phases 1–11.                                                                                                        |
| 4       | `lale.md` gaps: `vec2`/`vec3`/`vec4` wording, three vs five read-only members, old per-dimension bounds messages, missing `unsafe decl` cleanup-free rule, fill deep-copy, zero-before-product, singleton-slice `grow`, and the temporary embedded-string leak caveat.                                                          | All documented in `lale.md`.                                                                                                                                                                                  |
| 5       | `ARCHITECTURE.md` stale: §5.9 wrapper-layer index translation, §4.8 `length=10`, §5.12 only the rank-1 bounds message, IR format 1.1, §4.7 missing `ExtractArrayElement`/`Move`/`Destroy`, and the D1/D2/D9 rules missing from §5.14d/§5.9/§5.17.                                                                               | All corrected; §5.9 gains an Index Types subsection, §5.14d the `ref`-argument rule, §5.17 the assignment-wrap rule; IR serialisation shows `2.0`.                                                            |
| 6       | `roadmap.md`: 255 grammar rules / 85 IR instructions, 55 tests in the wrong path, “`length of` also applies to vectors”.                                                                                                                                                                                                        | Now 285 / 86, 63 tests in `tests/tooling/test_suite_tests.rs`, and rank-1 arrays.                                                                                                                             |
| 3(d)    | Phase 10 (compiler OOM robustness) had never been started.                                                                                                                                                                                                                                                                      | Implemented as its own phase: `src/compiler_oom.rs`, `tests/tooling/compiler_oom_tests.rs`, `ARCHITECTURE.md` §4.11.                                                                                          |

## Deferred (not planned here)

Per the version plan (§6.2) and roadmap §3.2.1:

- **1.1 (post-1.0 refinements):** recoverable allocation failure (`may fail`)
  and reference-liveness (`drop r`).
- **2.0.0:** ranged views (`view of T`, `xs[a to b]`), `readonly view`, view
  rendering, the view freeze rule, compiler-inferred read-only references,
  zero-copy + own at the FFI boundary, and `usize` / `isize`. (The grammar parses
  `view of T` from Phase 1 and reports "not implemented yet"; the functional view
  layer is 2.0.0.)
- **Later:** flexible `inline array of T of len elements` fields,
  `view of view of T`, and escaping references via provenance/lifetime analysis.

These are additive and must not be pulled forward into the 1.0.0 phases above.

## Verification and traceability

The corner-case test matrix (§7) is the cross-cutting acceptance suite
(zero-extent Z1–Z4, mathematics M1–M2, pivot/singularity P1, FFI F1,
declaration/fill D1). The P1 group additionally enforces the Tier C
bit-determinism contract (§3.7). Build and clippy must pass per the project's
own build rules (`cargo build --workspace`, `cargo clippy --workspace -- -D
warnings`).

The following table traces each normative requirement to its phase, responsible
subsystem, verification method, and release gate. "Phase" is the immediate
check; "1.0.0" means it is also a final acceptance gate.

| Requirement                                                      | Phase       | Subsystem                 | Verification                                                                                               | Gate  |
| ---------------------------------------------------------------- | ----------- | ------------------------- | ---------------------------------------------------------------------------------------------------------- | ----- |
| `array of T` / rank prefix recognised                            | 1           | parser, semantic          | parse + recognition test; grep checklist                                                                   | Phase |
| Rectangular vs jagged distinction                                | 1           | semantic                  | initialiser-shape tests                                                                                    | Phase |
| `ref of` / `view of` / `readonly` gated                          | 1           | grammar, semantic         | gated-rejection tests                                                                                      | Phase |
| Bracket spellings removed atomically                             | 3d (switch) | grammar, AST, IR          | build + migrated tests                                                                                     | Phase |
| Operator/diagnostic rename (§4.2.14)                             | 2b-ii       | semantic, interpreter     | rename + `.elements` tests                                                                                 | Phase |
| `array of T` reaches IR as a dynamic array                       | 2b-i        | IR, interpreter           | descriptor tests                                                                                           | Phase |
| `inline` field-only modifier                                     | 1           | grammar, semantic         | context-rejection tests                                                                                    | Phase |
| Static extents preserved to IR                                   | 2           | IR, symbol, serialisation | extent round-trip test                                                                                     | Phase |
| Descriptor layout (rank-1 32 B, no capacity)                     | 2           | IR, ABI, interpreter      | offset/size tests                                                                                          | Phase |
| Aggregate layout (alignment, padding)                            | 2           | IR, interpreter, FFI      | ABI layout tests                                                                                           | Phase |
| Ownership provenance (heap vs non-heap)                          | 2           | interpreter, runtime      | mutation + destruction tests                                                                               | Phase |
| Clone/move/destroy of nested values                              | 2           | IR, interpreter           | deep-copy vs descriptor-copy tests                                                                         | Phase |
| IR serialisation (`array<i32>`)                                  | 2           | IR                        | round-trip tests                                                                                           | Phase |
| Read-only descriptor fields                                      | 2           | semantic                  | assignment-rejection tests                                                                                 | Phase |
| Deep copy / move / moved-from                                    | 3           | semantic, IR              | copy/move tests                                                                                            | Phase |
| Static folding + static→heap transition                          | 3           | IR, interpreter           | global mutation + leak test                                                                                | Phase |
| Jagged lifecycle (recursive ownership)                           | 3           | interpreter               | nested-array move/destroy tests                                                                            | Phase |
| Optional dynamic arrays (`array of T?`)                          | 4b-0        | semantic, IR, interpreter | optional-array construct/copy/destroy                                                                      | Phase |
| Dynamic-array struct fields                                      | 4b-1        | semantic, IR, ABI         | field construct/copy/destroy + layout                                                                      | Phase |
| Fill grammar (§4.2.13)                                           | 3           | grammar                   | fill-literal tests                                                                                         | Phase |
| Freeze tracking (six cases)                                      | 4           | semantic                  | freeze-rejection tests                                                                                     | Phase |
| Reference-origin validation                                      | 4           | semantic                  | rvalue-rejection tests                                                                                     | Phase |
| Escape checks (return/store local/param)                         | 4           | semantic                  | escape-rejection tests                                                                                     | Phase |
| Global-reference eligibility                                     | 4           | semantic                  | whole-module scan tests                                                                                    | Phase |
| `ref of text` / `ref of binary` + freeze                         | 4           | semantic                  | text/binary freeze tests                                                                                   | Phase |
| `grow`/`shrink` behaviour (§2.1.8)                               | 4b-2        | semantic, interpreter     | survivor-move/zero-extent tests                                                                            | Phase |
| `ref to` / `copy of` creation                                    | 4           | grammar, semantic         | origin/rvalue tests                                                                                        | Phase |
| FFI boundary (pointer/count, no marshalling)                     | 5           | FFI                       | arity/type tests                                                                                           | Phase |
| FFI unit warning/error                                           | 5           | unit analysis             | unit tests                                                                                                 | Phase |
| FFI return forms + two zero rules                                | 5           | FFI                       | return-form + pointer tests                                                                                | Phase |
| Return-type ownership (`copy` import-only)                       | 5           | grammar, semantic         | return-grammar tests                                                                                       | Phase |
| Vector/matrix migration (no silent drops)                        | 6           | semantic, IR, interpreter | full inventory tests                                                                                       | Phase |
| determinant/inverse bit-determinism                              | 6           | interpreter               | P1 Tier C                                                                                                  | Phase |
| `export C fn`                                                    | 7           | grammar, semantic, IR     | plain-name + C-type-rule tests                                                                             | Phase |
| “Count never changes” stack lowering (§6.1.3)                    | 9           | semantic, IR, interpreter | `stack_lowering_tests`: IR slot/no-malloc, de-optimisation fixtures, `.dimensions`, roundtrip, alloc sweep | Phase |
| Compiler OOM robustness (no size cap; C4-7)                      | 10          | compiler allocator, CLI   | forced-allocation-failure subprocess test; message + exit status                                           | 1.0.0 |
| `ref` argument is addressable (R1)                               | 11.1        | semantic                  | positive/negative call tests                                                                               | 1.0.0 |
| Per-function state isolation (R2)                                | 11.2        | semantic                  | four regression tests                                                                                      | 1.0.0 |
| Index typing (R3a/R3b)                                           | 11.3–11.4   | semantic, IR              | non-integer rejection; width-rule tests                                                                    | 1.0.0 |
| Static-zero `grow` fill (R5)                                     | 11.5        | semantic                  | literal-zero rejection; runtime-zero no-eval                                                               | 1.0.0 |
| Optional-array `ref` parameter (R6)                              | 11.6        | semantic                  | reject/specify tests                                                                                       | 1.0.0 |
| Located AST-build errors (R7)                                    | 11.7        | AST builder               | `file:line:col` assertions                                                                                 | Phase |
| Debug unit rendering (R8)                                        | 11.8        | interpreter               | `"unit": "elements"` assertions                                                                            | Phase |
| Inline extent message (R9)                                       | 11.9        | semantic                  | message assertion                                                                                          | Phase |
| Documentation pass (R11/E7)                                      | 11.10       | docs                      | prettier + markdownlint; grep checklist                                                                    | Phase |
| Row → test traceability (R12)                                    | 11.11       | docs, tests               | all 89 rows resolve                                                                                        | Phase |
| Ownership stress suite (process)                                 | 11.15       | IR, interpreter           | leak detector + `--alloc-fail-at` sweep                                                                    | 1.0.0 |
| ABI descriptor contract (process)                                | 11.17       | docs, ABI                 | layout statements present                                                                                  | 1.0.0 |
| Declared capabilities; read-only-reference note (§4.2.1, §4.2.2) | 1, 4        | docs, semantic            | `ARCHITECTURE.md §5.2` / `§5.14d` present; `readonly` grammar + variance tests                             | 1.0.0 |

✅ Tests for resizing **failure** exist:
`rank_one_grow_allocation_failure_leaves_the_old_array_intact`,
`rectangular_grow_allocation_failure_leaves_the_old_array_intact`, and
`rectangular_shrink_allocation_failure_leaves_the_old_array_intact`
(`tests/runtime/grow_shrink_tests.rs`). They pin that a fatal allocation failure
leaves the old value intact, and that after a successful resize only the live
value (survivors plus added elements) remains (§4.2.4, Annex B).

## Risks

- **Silent array mis-recognition** (Phase 1) — the only gap that yields wrong
  compilation rather than a loud failure; hence the merged-PR grep checklist.
- **Source-language switch** (Phase 3d, after Phase 3) — removing the bracketed
  type spellings is a breaking, workspace-wide change; it must migrate every
  example, test, and standard-library use in one commit.
- **Vector-type removal** (Phase 6) — removing `vec2`/`vec3`/`vec4` and
  `vector_type` is a second breaking source change; it must run the §4.2.8 audit
  and migrate every use atomically, like the bracket switch.
- **Struct layout** (Phase 2) — the largest single gap; `inline` C compatibility
  depends on correct offsets, alignment, and padding, replacing the 64-byte
  hardcode.
- **Ownership provenance** (Phase 2) — getting it wrong frees static memory or
  leaks heap allocations; it must land before Phase 3's static folding is
  trusted.
- **Freeze tracking** (Phase 4) — the most intricate semantic pass; root freeze,
  element-level freeze, escape checks, and global-reference eligibility must all
  land together or the reference rules are unsound.
- **IR/ABI rewrite** (Phase 2) — substantial, spans `src/ir/types.rs`,
  serialisation, and `MemoryManager`, and is built on by later phases, so it must
  stabilise before Phase 4.
- **Migration audit completeness** (Phase 6) — silently dropping a
  `vec2`/`vec3`/`vec4`/matrix operation is the failure the audit exists to
  prevent; the inventory must run before any removal.
- **Stack-lowering escape** (Phase 9) — ✅ **Accepted risk** (implemented,
  mitigated fail closed). A missed escape route would let a frame buffer outlive
  its storage: a lowered array's descriptor points at an `alloca` in the
  function's frame, so if a pointer or descriptor derived from it survives the
  return — stored in a global or suite variable, returned, passed to FFI,
  converted to a raw `pointer`, or exposed through an `inline` field — a later
  read or write reaches dead stack memory. That is silent wrong behaviour (or a
  crash) rather than a compile error, and it is the one failure mode the
  “best-effort, never a semantic promise” framing does not cure: an unlowered
  array is always safe, a wrongly lowered one is not. The risk is accepted
  because the lowering is an optimisation that never changes a program's
  meaning as long as the analysis fails closed: the analyzer clears
  `variables.stack_lowerable` on every known escape, resize, or whole-array
  write route, IR generation re-checks eligibility and keeps the heap on any
  doubt, and every route (`grow`, `shrink`, whole-variable reassignment, a
  runtime count, `.ptr`, `pointer to`, `ref to`, a `ref` argument, storing the
  array into an `inline` field, a return, a loop-body declaration, a
  global/suite store, and a copy binding) has a fixture in
  `tests/runtime/stack_lowering_tests.rs`. A returned local stays excluded
  because the current return path moves the payload while §6.1.3 assumes a heap
  copy. The fixed-slot and owning-element obligations are met: `Destroy` still
  runs element destructors exactly once under stack provenance and the frame
  owns no heap payload.
- **Compiler OOM reporting** (Phase 10) — the allocator hook must not allocate
  while reporting, and cannot intercept an OS `SIGKILL`. It must fail closed (a
  clean message and exit) wherever the allocator returns null.
- **Review follow-up scope** (Phase 11) — the P0 fixes touch ownership lowering
  and the per-module analysis loop; each must stay a contained fix with a
  before/after regression, not a refactor. R2's save/restore must be checked
  against a real cross-function rule (a global reference, for example) so the
  isolation does not hide a genuine diagnostic.

## Annex — proposal/plan divergences awaiting a decision (2026-11-22)

This annex is the record of the verification pass that compared the
implementation and this plan against the normative proposal
([LDP-0003](LDP-0003-dynamic-arrays-and-views.md)). **Category 1** (the code
deviated from an explicit proposal rule) was fixed directly; its items are
summarised first so the record is complete. **Categories 2–4** are recorded;
a resolved item carries a `✅` entry stating what was applied and where, and
the remainder still need a decision. Until a decision is taken, the proposal
stays normative. The 2026-11-27 review findings that are not annex items are
scheduled in Phase 11.

### Category 1 — fixed in this increment

| #    | Proposal rule                                                                         | Correction                                                                                                                                                                                                                                                                                                                                                                           | Regression test                                                                                                    |
| ---- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------ |
| H-1  | §2.1.9/§2.1.13: the array properties are type-directed; Lale has no reserved words    | A user field named `elements` or `dimensions` is ordinary storage again; only an array operand reads the property.                                                                                                                                                                                                                                                                   | `test_elements_and_dimensions_fields_are_allowed` (semantics)                                                      |
| H-2  | §2.1.6: a module-level initialiser is a compile-time constant, with no size limit     | The hidden 1,048,576-element folding cap is gone; a larger fill still folds to static data.                                                                                                                                                                                                                                                                                          | `a_global_fill_above_the_former_fold_cap_is_static`                                                                |
| H-3  | §2.1.6: module load performs no allocation                                            | An owning global initialiser is folded **before** its constructor is generated, so a struct-with-array global emits no constructor call at load.                                                                                                                                                                                                                                     | `a_global_struct_with_an_array_field_folds_before_construction`                                                    |
| H-4  | §2.1.5, §3.7: a fill has a statically known shape and unit                            | A rank-N fill keeps its extents for the static shape table (`fill_dims`), so a unit-bearing `determinant` is checked at compile time.                                                                                                                                                                                                                                                | `p1_10_determinant_unit_is_static_for_a_fill`                                                                      |
| H-5  | §2.1.7: a zero-product shape needs no initialisation                                  | A function-local declaration may mix a static zero extent with runtime extents; the descriptor is built at run time.                                                                                                                                                                                                                                                                 | `z2_07_runtime_extent_beside_a_static_zero_is_accepted`                                                            |
| H-6  | §3.1.2: reassignment releases the value it replaces                                   | Reassigning a `text` variable frees its previous buffer (T-040), including a value read out of an array.                                                                                                                                                                                                                                                                             | `text_reassignment_releases_the_previous_buffer`                                                                   |
| H-7  | §2.1.8: a nested field path is a valid assignment target                              | `o.inner.items[i] = v`, `o.inner.items = v`, a nested `inline` field, a nested `text` field, and nested `grow`/`shrink` all rebuild the root value.                                                                                                                                                                                                                                  | `nested_struct_field_array_writes`, `inline_array_field_at_depth_three_writes`, `nested_struct_field_array_resize` |
| H-8  | §2.1.4: a rectangular full index lists every index and extent                         | A rank-N full index reports `index=[…], dimensions=[…]`; rank 1 keeps `index=N, elements=M`.                                                                                                                                                                                                                                                                                         | `z2_03_…` (updated) and the three matrix bounds tests                                                              |
| H-9  | `lale.md` § Variables Inside Loops: a body declaration runs on every pass             | A module-scope `var` or `unsafe decl` inside a loop body is frame-local, not a one-time IR global, so its initialiser runs each pass.                                                                                                                                                                                                                                                | `a_top_level_loop_body_declaration_reinitialises_each_pass`                                                        |
| H-10 | §2.1.8: a member belongs to the type of the object it is read from or written through | A field name is resolved against the object's **own** layout. Scanning every layout could pick an unrelated struct that shares the name — every `optional_T` has a `value` field — so `o.inner.value` on a struct with a `value` field resolved to the optional's payload at offset 4 or 8, depending on hash-map order.                                                             | `a_shared_field_name_resolves_against_the_object_type`, `a_nested_field_named_value_uses_the_containing_struct`    |
| H-11 | §2.1.8/§4.2.16: an enum value's payload fields live in its flat word slot             | The destructors load the enum value's slot **as the active variant struct** and extract payload fields by their variant field index (`clear_enum_value`'s pattern). The old code indexed the flat slot by the variant-relative index; a `text` spans three words, so the field after it was read from the middle of the preceding payload, freeing one buffer and leaking the other. | `enum_variant_with_two_text_fields_releases_both`, `enum_variant_with_text_after_a_scalar_releases_both_texts`     |

H-9 also removed a trap hidden by the earlier code: folding a loop-body
declaration made it initialise once while the body still relied on a reset.
Scalar globals keep their runtime computation, so a float overflow still traps
instead of folding to `Infinity`.

H-10 and H-11 were found after the Phase 11 decisions landed: the completed
ownership suite exercised two nested field paths that the earlier tests did not,
and the deterministic-offset probe (`--print-ir` on the same program, repeated)
exposed the hash-map dependence behind H-10. Both fixes are local to field and
payload resolution; no rule changed.

### Category 2 — the proposal is internally inconsistent or an example is invalid

The code is not at fault in this category; the text was restated or the
example replaced. All five are resolved.

#### C2-1 — The Z2.03 row contradicts §2.1.4's rectangular diagnostic

§2.1.4 requires a rectangular access to list every index against every extent:

```text
ERROR at program.lale:4:12: array index out of bounds (index=[2, 5], dimensions=[3, 4])
```

The Z2.03 row of §7.3, for `no_columns[1][1]` on a `3 by 0` matrix, quoted
`index=1, elements=0` — the rank-1 form. One access cannot produce both. The
implementation follows §2.1.4 for every rank above 1 and keeps the rank-1 form
for rank 1; the test now expects `index=[1, 1], dimensions=[3, 0]`.

**✅ Decided (2026-11-24):** Z2.03 is restated in the list form, and every quoted
diagnostic uses the implementation's `", "` separator (§2.1.4's examples and
§7.1.2's harness fragments are updated to `[2, 5]` / `[3, 4]`). The alternative —
amending §2.1.4 so a zero failing extent keeps the rank-1 form — is rejected: it
would make the message depend on the extent's value and diverge from Z2.04 and
the matrix rows.

#### C2-2 — Unit placement in an extent clause is not the accepted spelling

§2.1.5 and `lale.md` (Arrays with Physical Units) write the unit **before** the
extent:

```lale
var positions as array of f64 in <m> of 10 elements filled with 0   // ❌ does not parse
```

The parser accepts the unit **after** the element-creation clause:

```lale
var positions as array of f64 of 10 elements filled with 0 in <m>   // ✅
```

The plan's Phase 6c records the accepted order, but the proposal and the user
guide still show the rejected one; a reader copying the guide gets a grammar
error.

**✅ Decided (2026-11-24):** the unit moves to the end in all three places —
proposal §2.1.5, `lale.md`'s _Arrays with Physical Units_, and §8.0's surface
table — so every example reads `… of 10 elements filled with 0 in <m>`. The
grammar and the implementation are unchanged. Extending the grammar to accept
the leading position is rejected: the unit is a declaration suffix, not part of
the type (`var_symbol`, `decl_symbol`, `type_field`, `fn_parameter`, and
`signature_return` each parse their own trailing `in <unit>`), so a unit inside
`array_type_core` would have to be carried back out of the type through the AST
and every consumer, and both orders would then parse, leaving no single
canonical spelling. The proposal's own §7.6 fixtures already use the trailing
order, and Phase 6c records the same correction.

#### C2-3 — `#unit of` over an expression works, although the plan and T-046 say it does not

Phase 6d, decision 5 says “`#unit of determinant(m)` is not expressible”, and
`TODO.md` [T-046] says it “ICEs on anything but a global or a member field”.
Both probe forms work today:

```lale
write #unit of determinant(m)   // <K³>
write #unit of (a dot b)        // <m⋅s>
```

P1.10 now has a test (`p1_10_determinant_unit_is_static_for_a_fill`), and M1.01's
spelling is the same expression form.

**✅ Resolved (2026-11-24):** the entry quoted pre-fix wording that commit
`c207591` had already replaced in the same increment. Phase 6d decision 5 now
reads “`#unit of determinant(m)` is now expressible”, [T-046] is marked
resolved, and `p1_10_determinant_unit_is_static_for_a_fill` pins the expression
form. Re-probing found no residual limitation: a local scalar (declared or
inferred unit), a local array element, a parameter, a call returning a
unit-bearing array, `determinant(m)`, and `a dot b` all resolve. The only
nearby rejection is not a `#unit of` limit — `determinant` of a unit-bearing
matrix with a runtime extent is rejected because its result unit would not be
static (§3.7). One observation, not a defect: a dimensionless operand prints an
empty string, since there is no unit to show.

#### C2-4 — Stale claims in this plan

These paragraphs describe an earlier state and now disagree with the code. The
annex records them so they are not mistaken for current rules; restating them is
a documentation edit, not a code change.

| #   | Where                   | Claim                                                                          | Current fact                                                                                                   |
| --- | ----------------------- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------- |
| a   | Phase 2b, reminders     | Tag `v0.2.0` once Phase 3d lands                                               | Phase 4a-i says `v0.2.0` still waits for the whole reference model; the two gates disagree.                    |
| b   | Phase 3b, gaps          | A non-constant global initialiser “is accepted and constructed at module load” | V-8 made it a compile error; the `static_folding_tests` rejection tests pin it.                                |
| c   | Phase 3b, not folded    | An initialiser above 1,048,576 elements and a jagged element are “not folded”  | Both fold; the cap is gone and jagged globals are static data.                                                 |
| d   | Phase 3c, still open    | “the jagged static fold belong to later phases”                                | The bullet directly above it says jagged globals fold; the sentence is a leftover.                             |
| e   | Phase 3d                | “Rewrite `examples/complex.lale:73` to the new fill form”                      | The declaration is at line 78 and already uses `of 41 elements filled with …`.                                 |
| f   | Phase 4a-i, root freeze | The freeze covers “`shrink`, and whole-array reassignment”                     | `grow` is frozen too (probe: “cannot resize 'xs' while a reference to it is live”); the sentence omits it.     |
| g   | Phase 4b-2              | “A rectangular partial index (`m[2]`) is a borrowed view”                      | §2.1.7 says it is an **lvalue**, not a view; §3.5's view is the deferred ranged form.                          |
| h   | Phase 4c                | The behaviour list still includes “a `fill` whose count must agree”            | Phase 8 removed the explicit-count form; a fill carries its extent in the clause, so there is no second count. |
| i   | Phase verifications     | Test counts such as “the suite is 3977 tests”                                  | They are historical snapshots; the current suite count is recorded under Coverage below.                       |

**✅ Resolved (2026-11-24):** every claim was restated in place; (g) also
aligned the one implementation message that repeated the wrong term:
(a) the tag gate now matches Phase 4a-i (whole proposal, through Phase 7);
(b) the non-constant initialiser is recorded as rejected by V-8, in both the
gap note and the test description; (c) the "not folded" list is marked
superseded and points at the folder extension; (d) the jagged static fold is
removed from 3c's deferred list; (e) the Phase 3d record cites line 78 and the
clause spelling, and the completed rewrite leaves the work-item list; (f) `grow`
joins `shrink` and whole-array reassignment in the root-freeze rule; (g) the
partial index is described as an lvalue, not a view (§2.1.7), and the resize
diagnostic now says “a stored sub-array of the rectangular block, not an owning
binding” instead of “(a view)” (`test_grow_rectangular_sub_object_is_rejected`
asserts the new text); (h) the fill carries its own count; (i) the plan's header
now states that every phase-verification count is a snapshot, with the current
counts recorded under _Coverage (2026-11-22)_ and the annex's _Current counts_.

#### C2-5 — The plan's M-1 record still reserves `elements` and `dimensions`

The Second-pass findings entry says the two names “are reserved because their
result types are built by dedicated code paths” and cites
`test_elements_and_dimensions_fields_are_reserved`. That rule was removed in
this increment: the property is type-directed, a user field of either name is
ordinary storage, and the test is now
`test_elements_and_dimensions_fields_are_allowed`.

**✅ Resolved (2026-11-24):** the M-1 entry now records the current rule — the
property is type-directed, all five names (including `elements` and
`dimensions`) are usable as declared field names, and its test list names
`test_elements_and_dimensions_fields_are_allowed`. The finding above is kept as
the record.

### Category 3 — the proposal is silent and the plan added a rule

Each rule below is implemented and tested; each needed either ratification in
the proposal or removal from the plan. All five are resolved.

1. **C3-1 — A module-level `unsafe decl` must have a zero-product shape.**
   `unsafe decl xs as array of i32 of 5 elements` at module scope is rejected:
   “module-level storage is static data … Declare it inside a function instead.”
   The rule follows from §2.1.6 (no allocation at load), but the proposal's
   §2.1.2/§2.1.11 never said that `unsafe decl` is restricted this way.
   **✅ Resolved (2026-11-24):** §2.1.2 now states the rule at the `unsafe decl`
   discussion, with both examples (a 1000-element declaration rejected at module
   scope and a zero-product shape accepted), and `lale.md`'s stale
   `unsafe decl buffer as array of u8` example — which lacked its extent clause —
   now shows a valid scalar declaration plus the array extent and placement rule.
   The alternative, a static descriptor with a null payload, is rejected: the
   descriptor would report an element count it cannot address.

2. **C3-2 — Optional arrays (`array of T?`).** Construction from a literal, a
   stored value, an owned rvalue, and `nothing`, plus the copy/move rules on
   reassignment, were specified only in Phase 4b-0. The proposal used optional
   arrays as `inverse`'s result type (§3.7, §4.2.8, M1.11, P1.02) and as the
   conditional-`grow` operand (Annex B); its other `T?` mentions only excluded
   it as an `inline` element type or as a cleanup-needing `unsafe decl` element
   (§3.2.1, §2.1.2). The declaration, construction, copy, move, and clearing
   rules were nowhere.
   **✅ Resolved (2026-11-24):** §2.1.2 now states the construction surface
   (`nothing`, an auto-wrapped owning array, the `?` binding to the outermost
   array, `has value` / `value of`, the accepted positions, and the §2.1.6 rule
   for globals); §3.1.2 states the ownership rules (lvalue copy vs rvalue move,
   reassignment releasing the previous payload, `nothing` clearing it,
   destruction, and the `ref of array of T?` rejection). The Phase 4b-0
   `==` / `!=` with `nothing` item is implemented at the same time: it lowers to
   the optional tag's presence test for any `T?` (arrays and scalars), both
   operand orders work, and `nothing` against a non-optional operand is a
   semantic error. Declaring optional arrays a general language feature outside
   this proposal is rejected: §3.7's contract and Annex B already depend on the
   type.

3. **C3-3 — `/` and `%` are element-wise for arrays.** Phase 6a implements
   `+`, `-`, `*`, `/`, `%` element-wise where §3.7 lists only “existing
   component-wise `+` / `-`” as an example and explicitly says `*` between two
   arrays is _not_ element-wise (`*` is matrix multiplication or rejected).
   **✅ Resolved (2026-11-24):** §3.7 now enumerates the element-wise set as
   `+`, `-`, `%`, and `⊘` (Hadamard division), keeps scalar `*` and the matrix
   rules explicit, and states that `/` is scalar-only. The implementation
   withdrew `/` between arrays: `a / b` is a semantic error directing to `⊘`
   (Lale has no matrix division), and `⊘` is the sole element-wise quotient
   spelling. `%` stays element-wise; it has no matrix counterpart. The “remove
   `/` and `%`” alternative is rejected: `%` is unambiguous, and the ambiguity
   of `/` is removed structurally by giving the pointwise quotient its own
   operator. Documented in `lale.md` (Hadamard division, the MATLAB/Julia
   contrast, the scalar reciprocal) and `ARCHITECTURE.md §5.20`; tested by
   parser, semantic, runtime, unit, and zero-divisor fixtures.

4. **C3-4 — Enum-variant array fields.** After [T-044] a variant payload can
   hold an array, and a fill accepts a variant without `as`. The proposal
   discusses neither enums nor variant payloads.
   **✅ Resolved (2026-11-24):** §3.1.2 now states that a variant payload
   follows the ordinary copy, move, and destruction rules. The `filled with`
   variant without `as Enum` is the fill's ordinary typed-context rule — the
   element position supplies the enum type — not an array-specific surface; it
   is recorded with the fill semantics in V-8.

5. **C3-5 — The C-ABI type enumeration.** Phase 7 fixes the allowed set
   (`i8`–`i64`, `u8`–`u64`, `f32`, `f64`, `byte`, `bool`, `pointer`, and
   C-compatible structs) and the rejected set. §3.3 defines ownership and
   marshalling at the boundary but does not enumerate types.

   **What the implementation enforces.** `src/semantic_analysis/c_abi.rs`
   (called by semantic analysis and repeated by IR generation for dependency
   modules) allows the fixed-width integers and floats, `byte`, `bool`,
   `pointer`, and a user `type` whose every field is allowed; an
   `inline array of T of n elements` field is checked through `T`, because its
   elements are contiguous bytes. It rejects `array of T`, `text`, `binary`, `T?`, enums,
   references (`ref of` / `view of`), `f16`, `char`, a `type` with an owning
   field, an empty `type`, and a recursive `type`. Units do not affect layout;
   field visibility does not either.

   **Why.** An `export C fn` has **no marshalling layer** — the declaration is
   the C signature — so every parameter and the return must have a C layout.
   A dynamic array, `text`, and `binary` are descriptors; `T?` is the packed
   `{is_present, value}` struct; an enum is a tag plus a variant payload; a
   reference is a Lale handle; `f16` has no portable C type; Lale `char` is a
   4-byte Unicode scalar value, not C `char`; and an owning field's buffer may
   only be freed by Lale's allocator. The import direction is different:
   `import fn` maps C types in, marshals `text` / `binary`, and returns arrays,
   `text`, and `binary` through the `ref` / `copy` descriptor contracts.

   **Where the rule is stated today.** `lale.md` has the user-facing
   allowed/rejected table (Export Symbols) and the scalar-to-C mapping (Type
   Mapping); `ABI_SPECIFICATION.md §4` has the rejected list, the struct rule,
   and the import return contracts; Phase 7 above records the implementation
   and its tests. The proposal's §3.3 says only “only C-compatible types are
   allowed” and shows an array rejection; §4.2.5 covers the import baseline but
   not the export set.

   **Sub-gaps even in the existing statements.** `ABI_SPECIFICATION.md §4` does
   not list the allowed scalar set (`i8`–`i64`, `u8`–`u64`, `f32`, `f64`,
   `byte`, `bool`, `pointer`) or the empty/recursive-type rejections that the
   compiler enforces; `lale.md`'s “a `type` whose fields are all allowed” does
   not mention them either. The import/export asymmetry (marshalling on import,
   none on export) is stated in the ABI spec but not in the proposal.

   **✅ Resolved (2026-11-24):** §3.3 publishes the enumeration — the permitted
   scalars, `byte`, `bool`, `pointer`, and non-recursive all-allowed structs
   (including `inline` array fields), the rejected descriptors, `text` /
   `binary`, `T?`, enums, references, `f16`, `char`, and owning fields, with
   the reason for each — and points at `ABI_SPECIFICATION.md §4` for byte
   layout. `ABI_SPECIFICATION.md §4` points back at §3.3 as the single
   enumeration home; `lale.md` keeps the user-facing summary (now stating the
   non-recursive rule). §4.2.5 records the placement.

### Category 4 — known limitations recorded by this plan

Items 1, 4, and 5 are general limitations transferred to `TODO.md`; they need
no array decision and are closed **for this document**. ☑ marks a transfer
(the underlying issue stays open in its TODO item), while ✅ marks an issue
resolved in general. Item 2 is resolved in general --- its TODO owner [T-045]
was fixed in Phase 11.13 (decision D6); item 3 is resolved; item 7 is resolved
by **Phase 10** (compiler OOM robustness, no language size cap); item 6 is
**open** and activates with a second backend — it is not outstanding array
work. Item 8 was a silent-error decision; it is now resolved by flattening the
memory model.

1. **C4-1 — Reciprocal units cannot be written** — **☑ Resolved for this
   document by transfer to [T-047]; not an array limitation.** The array side
   (`inverse`'s reciprocal unit) is implemented and tested; the missing `<1/K>`
   spelling is general unit grammar.
2. **C4-2 — A dependency module's semantic diagnostics are dropped** —
   **✅ Resolved (2026-11-27).** Fixed in Phase 11.13 (decision D6): each
   module's errors and warnings are accumulated in the compilation-order loop,
   reported against that module's own path, and compilation fails on any
   error. The array escape, freeze, unit, and element-type rules are therefore
   enforced in `use`d modules; the C-ABI variant keeps its IR backstop. The
   root cause was general ([T-045]), not an array limitation.
3. **C4-3 — An `Optional(text)` element copy bypasses the checked leaf** under
   `--alloc-fail-at` (A-2's known limit). **✅ Resolved (2026-11-27).** The probe
   found the note understated and mislabelled the shape:

   - Optional element types have no spelling in 1.0.0 (§2.1.2), so the literal
     "`Optional(text)` element" cannot occur.
   - The reachable shape is an `Optional(text)` **field** of a struct that is
     copied (a struct element of an array, for example). The same leak occurs
     with no optional and no array at all: a struct with two `text` fields
     copied by value abandoned the first field when the second copy failed.
   - The cause was the copy dispatch. A type that owned only `text` / `binary` /
     optional payloads (no dynamic array) lowered its whole copy to the
     interpreter's `DeepCopy`, which has no compiled failure branch; and even
     the compiled struct copy did not track the fields it had already built.

   What changed:

   - `emit_owned_value_copy_guarded` copies **any** optional whose payload owns
     heap data (presence branch, payload copy, rebuild) and carries the
     enclosing cleanup frames into the payload.
   - A struct copy records each owning field, and a fill / array / parameter /
     argument copy records each completed value, as a `CopyCleanup::Value`
     frame. A failure releases the frames innermost-first.
   - The copy dispatch uses `type_owns_heap_data` instead of
     `type_owns_dynamic_array` for by-value parameters, returns, variable
     bindings (including a field or element read), whole-variable assignments,
     field/element assignments from an array-element borrow, constructor
     arguments, array-literal elements, and fill slots. A fill seed read from
     stored storage is copied into the fill, so its per-slot copies and its
     post-loop release cannot consume the origin.
   - Enum copies dispatch on the active variant and copy each owning payload
     field through the compiled path.
   - Expression-level copies (a literal element, a fill seed, a constructor
     argument) inherit the enclosing frames through `IrGenerator::copy_frames`,
     so a nested call cannot bypass them.

   Tests: `struct_element_copy_releases_partial_fields_under_an_allocation_cap`,
   `struct_parameter_copy_releases_partial_fields_under_an_allocation_cap`,
   `optional_field_copy_is_released_when_a_later_field_fails`,
   `enum_payload_copy_is_cap_testable`,
   `constructor_argument_copies_are_cap_testable`,
   `fill_of_owning_elements_is_cap_testable`,
   `fill_seed_from_a_stored_element_copies_it`,
   `a_nested_copy_inside_a_literal_releases_the_enclosing_payload`, and the
   value-semantics regressions `binding_a_struct_from_a_stored_value_copies_it`,
   `binding_a_text_from_a_stored_value_copies_it`,
   `assigning_a_struct_from_a_stored_value_copies_it`, and
   `assigning_a_text_from_a_stored_value_copies_it`
   (`tests/runtime/dynamic_array_tests.rs`).

   Residual: the **enum text destructor** assumed a variant payload field was a
   direct `text`, so an enum whose payload was a struct with more than one
   `text` field leaked one buffer on a normal run. That leftover was [T-054],
   **✅ fixed (2026-11-27)** as H-11: the destructors and the text pass load the
   active variant struct and walk the variant-relative field path.

   The field-assignment ownership gap found by the same probe — a stored RHS was
   stored into a field without a copy, and the overwritten field was not
   released — was [T-055], **✅ fixed (2026-11-27)** as D5: struct-field
   assignment copies a stored owning RHS and releases the overwritten field.

4. **C4-4 — An integer `^` stays on the runtime path** — **☑ Resolved for this
   document by transfer to [T-005]; not an array limitation.** The interpreter
   computes it in floating point while keeping the integer result type, so
   folding would disagree with the program.
5. **C4-5 — A member read of a constant struct/enum global does not fold** —
   **☑ Resolved for this document by transfer to [T-052]; not an array
   limitation.** An element of a constant array does.
6. **C4-6 — Tier C is unverified until a second backend exists** (A-6), and a
   C-ABI export's C-side linkage is structural only (A-7). **⬜ Open — activates
   with the 1.0.0 AOT backend; no action is possible before it.**
   - **Tier C.** The acceptance matrix's cross-backend rows compare the
     interpreter with a second backend. With one backend there is nothing to
     compare, so the rows remain unverified. They activate with roadmap §3.2
     deliverable 5 (AOT backend) and are exercised by deliverable 9
     (interpreter/AOT conformance suite).
   - **C-side linkage.** `export C fn` is verified structurally (an exported IR
     function under its plain name) and callable from Lale, but no C caller
     exists until AOT can emit the symbol. The executed half activates with
     roadmap §3.2 deliverable 4 (C callback ABI under AOT).
   - **Tracking.** `TODO.md` [T-038] records the same two obligations under its
     “Open verification” note; this entry is the plan-side record.
7. **C4-7 — Folding has no size cap, so a huge global costs compiler memory.**
   **✅ Resolved (2026-11-27) — Phase 10 implemented.** The language keeps **no
   size cap**: the 1,048,576-element cap was a plan-only limit that contradicted
   §2.1.6 (H-2 removed it), and a cap would make some §2.1.6-conforming
   initialisers illegal. Phase 10 addresses the actual failure mode: when a
   compiler allocation cannot be served, `lale`'s global allocator prints a
   clear out-of-memory message (with the fold phase when applicable) and exits
   with status `1` instead of aborting inside the allocator. No warning
   threshold and no fallback to load-time construction. A 1,048,577-element
   `array of i32` remains a ~3 MB initialiser that folds quickly; the risk is an
   absurd initialiser, not a normal large one. A future proposal-backed size
   limit remains a separate decision and must be a loud compile-time error.
   Tests: `tests/tooling/compiler_oom_tests.rs`; contract:
   `ARCHITECTURE.md §4.11`.
8. **C4-8 — A write through a `ref` to a _nested_ `inline` field is lost.**
   **✅ Resolved (2026-11-24) by flattening the memory model.** A top-level inline
   field's bytes are addressable, so `r[i] = v` writes the struct's bytes
   (§3.2.3). A struct-typed field used to be one aggregate entry in the
   interpreter's memory model, so its inline field had no address: the view was
   built over a frame copy, and a write through it changed the copy only. The
   interpreter now lays an ordinary struct-typed field out at its ABI offset with
   its own fields flattened recursively (`store_value`), and reconstructs the
   value on load (`load_value_at`). Enum slots keep their payload fields whole in
   the word representation the `switch` binding and destructor read (T-044), and
   `GetFieldPtr` materialises an in-register field with the same typed layout.
   A nested inline view therefore addresses the origin, and both `ref to
o.inner.values` and the implicit reference an inline read produces write
   through. Test: `ref_to_a_nested_inline_field_writes_the_origin`
   (`tests/runtime/struct_array_field_tests.rs`). The layout now matches the ABI
   at every level, which also makes byte-level FFI access agree with the value
   model.

### Documentation coverage

- ✅ `lale.md` now states that a folded module-level initializer performs **no
  allocation at module load** (§4.2.7) and why the reference modifier is
  `readonly` rather than `const`.
- ✅ §4.2.1 (declared capabilities) and §4.2.2 (the read-only-reference note)
  are mapped in “Verification and traceability”; their behaviour is the
  `readonly` grammar (Phase 1) and the read-only reference tests (Phase 4), and
  the corresponding `ARCHITECTURE.md` subsections exist.
- ✅ §6.1.3's “count never changes” stack lowering is **Phase 9** — a 1.0.0,
  best-effort optimisation, implemented on 2026-12-20 (`ARCHITECTURE.md` §4.12).
  The proposal's §6.2 table places it in 1.0.0.
- The phase verification paragraphs keep their original test counts. They are
  snapshots, not current claims; this annex records the current count instead.

### Current counts

After the category-1 fixes, the C3-2 equality tests, the C3-3 Hadamard-division
work, the resize-diagnostic alignment, the C4-3 copy-dispatch fix, the
resize-failure tests, the Phase 11 follow-up (direct items, D1–D9, H-10/H-11),
the Phase 10 compiler-OOM tests, the Phase 9 stack-lowering tests, and the
cross-document consistency review (`byte` rejection, `a ⊘ b` diagnostics):
**4,062 tests** in the `lale` package (**4,063** in the workspace), clippy-clean,
and the acceptance matrix is green for every row the tests exercise.
`lale-validate` reports **0 HIGH / 1 MEDIUM / 139 LOW**. `examples/complex.lale`
hashes to `b370a8c7cffb7b3c28045df6d41dc7cbe5641a3e6e2448a2ba8c714f9b765ac7`,
plain and with `--roundtrip`.
