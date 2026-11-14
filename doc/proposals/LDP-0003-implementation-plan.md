# LDP-0003 Implementation Plan — Dynamic Arrays and Views

**Companion to** `LDP-0003-dynamic-arrays-and-views.md`. This plan orders the
work that proposal describes into implementation phases, each grounded in the
current codebase and in the concrete specification changes of §4.2. It covers
only the **1.0.0** scope: owned dynamic arrays, contiguous rectangular and
jagged forms, resizing, the narrow whole-range reference, the FFI boundary, and
the replacement of the specialised vector/matrix types. The deferred layers are
listed at the end but not sequenced here.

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

## Guiding order

The proposal's implementation-gaps section (§4.1) fixes a hard dependency order.
It is repeated here because the rest of the plan follows it:

1. The `is_array_type` predicate rewrite and the gated type grammar come
   **first** (Phase 1) — recognition only. Every dynamic-array form stops here
   with "not implemented yet", and the bracketed spellings remain the only
   working array syntax until the switch below.
2. Then the type system and the descriptor / ABI changes (Phase 2), including
   carrying static extents through to IR. That phase closes with the
   **source-language switch** (§4.2.15): the bracketed type spellings are removed
   in the same change that makes `array of T` reachable in IR, together with the
   operator/diagnostic rename (§4.2.14). Recognition-only Phase 1 deliberately
   does _not_ remove them.
3. Then value semantics, static storage, and the jagged lifecycle (Phase 3).
4. Then the semantic safety checks — root freeze before element-level freeze,
   `grow` / `shrink`, `ref to` / `copy of`, and `readonly` variance after
   `ref of T` is in the predicates (Phase 4).
5. Then the FFI boundary (Phase 5).
6. Then the vector/matrix operator migration (Phase 6).
7. The `C` modifier comes **last** (Phase 7).

Two further constraints bind the sequence: `grow` / `shrink` must **not** land
before the freeze-tracking pass that makes them reference-safe, and the
array-type predicate rewrite has a **merged-pull-request grep checklist** (a
silent miss there produces wrong compilation, not a loud failure).

## Phase 1 — Array-type recognition and gated type grammar

**Goal.** Make the compiler recognise `array of T` (and the `2D`/`3D` rank
prefix) as an array everywhere, and land the type-level grammar — `ref of T`,
`view of T`, `readonly`, and `inline` — as parse-and-gate forms. This phase is
**recognition only**: no dynamic-array value is lowered to IR, and the bracketed
spellings remain the working array syntax until the source-language switch at the
end of Phase 2 (§4.2.15).

**Current state.** Arrays are recognised by _string shape_: a type string like
`f64[5]` or `i32[3][4]` is tested with `contains('[')` / `starts_with('[')`. The
new spelling has no brackets, so it would be silently treated as a non-array.
The grammar already parses `array of T` (`array_type` rule), but the type-name
builder and every check below still look for brackets.

**Work items.**

- Introduce a structural `is_array_type` (and a rectangular/jagged split) and
  route every one of these call sites through it instead of a bracket test:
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

  The _value-side_ forms (`ref to x`, `copy of x`, `grow` / `shrink`) and the
  runtime `size of` operator are **not** in this phase: they land with the
  reference/resizing work in Phase 4 and the operator migration in Phase 6.

- Do **not** remove the bracketed type spellings here. They are removed at the
  source-language switch that closes Phase 2 (§4.2.15), in the same change that
  makes `array of T` reachable in IR. (`arr_index` keeps its indexing and
  array-literal roles, with `[]` the empty literal.)
- Distinguish rectangular (`2D array of T`) from jagged (`array of array of T`)
  in semantic analysis, and reject mismatched initialiser shapes for the
  rank-prefixed rectangular form (§4.2.12).
- State the `of` rule precisely (§4.2.10): `of` appears in **two** contexts —
  the type-constructor family (`array of T`, `ref of T`, `view of T`), where the
  argument is a **type** and chained forms nest right; and the extent clause
  (`of N elements`, `of n bytes`, `of n chars`) and `size of`, where the
  argument is a value or count. The grammar keeps these contexts distinct. (The
  `size of` operator itself lands in Phase 6.)
- Clean the grammar comment that still points at
  `doc/dynamic_arrays_and_views.md` and `§13.15`; update it to
  `doc/proposals/LDP-0003-dynamic-arrays-and-views.md` and `§4.2.15`.

**Exit criteria.**

- `array of i32` parses and is recognised as an array throughout semantic
  analysis — never collapsed to its element's scalar type. It does **not** reach
  IR in this phase; the dynamic-array descriptor and IR reachability are Phase 2.
- A grep for `contains('[')` / `starts_with('[')` returns only intentional
  matches (the shared predicate plus the retained bracket form).
- The bracketed spellings still parse. They are removed at the switch that closes
  Phase 2, not here.
- A rectangular initialiser with inconsistent row lengths is rejected, and a
  jagged initialiser with differing row lengths is accepted. (A jagged array
  rejected where a rectangular operand is required is a Phase 6 operator check.)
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
- IR serialisation round-trips rank-1, rectangular, jagged, and `inline` types
  without loss.
- The clone/move/destroy primitives are distinguishable (a deep copy is not a
  descriptor copy), and nested owning values clone/move/destroy correctly. The
  binding and moved-from rules are verified in Phase 3.

**Status (2026-11-13).** The type/layout/provenance/primitive work has landed:
`IrType::DynamicArray`, the descriptor sizes, the shared `Module::struct_layout`
used by the interpreter's struct store/load and by FFI, `Storage` provenance on
memory regions (static payloads are never released), and the `Move` and
`Destroy` IR instructions with interpreter handlers. `DeepCopy` remains the
clone primitive. Read-only descriptor fields are enforced for `text` and
`binary`; the array descriptor's own fields (`ptr`, `rank`, `count`,
`capacity`, `.elements`, `.dimensions`) become assignable targets only once
arrays reach the language in Phase 2b, so their enforcement follows that
switch. No `ir_gen` binding rules exist yet: the primitives are reachable from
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

### Phase 2b — the atomic source-language switch (§4.2.15 + §4.2.14)

Phase 2 is **not complete** until this switch lands; it is the phase's final gate.

**Why it is split (approved option b).** The switch's exit criterion requires the
workspace to stay green after the bracketed spellings disappear, but every
migrated declaration would then hit the semantic gate
(`dynamic array types (array of T) are not implemented yet`). The runtime must
therefore exist before the syntax flips. Three steps, each independently green:

1. **2b-i — runtime first, both spellings accepted.** Implement descriptor-based
   arrays behind `IrType::DynamicArray`: construction from an initialiser,
   indexing with bounds checks, `#count of` / `#size of`, and destruction. The
   bracketed spellings keep working and remain the regression baseline.
   _Exit:_ new-syntax programs construct, index, size, and free rank-1 arrays
   correctly; the existing suite is unchanged and green.
2. **2b-ii — flip the syntax.** Remove the bracket grammar and the semantic gate;
   make `array of T` / `ND array of T` the only array type spellings, and land
   the operator/diagnostic rename (`#count of` → `.elements` / `.dimensions`,
   `#size of` → runtime `size of` returning `u64 in <bytes>`). Migrate every use
   in `tests/`, `examples/`, `stdlib/`, and documentation.
   _Exit:_ the workspace builds and tests pass with no bracketed type spelling
   and no `#count of` / `#size of` left.
3. **2b-iii — cleanup.** Delete the gate and any dead machinery, confirm the IR
   spelling in `IR_SPECIFICATION.md`, re-run `lale-validate`.

Work items carried by 2b-ii and 2b-iii (unchanged from the original statement):

- Remove the bracketed type spellings (`i32[5]`, `[i32]`) from `type_name`.
  `array of T` / `ND array of T` become the only array type spellings, and they
  must reach IR as arrays (through the descriptor), not as scalars.
- Land the **operator/diagnostic rename of §4.2.14 here, not in Phase 6**:
  diagnostics report `elements=5`; `#count of` is removed in favour of
  `.elements`/`.dimensions`; `#size of` becomes the runtime `size of` returning
  `u64 in <bytes>` with shallow content size. It must move with the type spelling
  because an array operand of `#size of`/`#count of` is unusable once its type
  string is `array of T`; both currently fail loudly on that spelling.
- Migrate every in-repository use of the old **type** spelling _and_ the old
  operators in the same change (`examples/`, `tests/`, `std/`, documentation):
  `i32[10]` becomes `array of i32`, or `array of i32 of 10 elements` where the
  count is fixed; `#count of xs` becomes `xs.elements`. The fill literal
  `[fill with …]` is left untouched here; its grammar changes in Phase 3
  (§4.2.13), so examples that use it are touched again there — expected.
- `arr_index` keeps its indexing and array-literal roles; `[]` stays the empty
  literal and `[0]` a one-element zero array.

**Exit criterion.** The workspace builds and its tests pass with no bracketed type
spellings and no `#size of`/`#count of` uses remaining, and `array of T` reaches
IR as a dynamic array.

**Standing reminders for this workstream.**

- Tag the concluding commit `v0.2.0` once 2b-iii lands and the suite is green;
  that tag marks the array implementation.
- Refresh `doc/silent_errors_audit.md` at this release boundary (`doc/TODO.md`
  [T-018]); it still records compiler version 0.1.0.
- `[T-036]` optional packing: the interpreter still uses a fixed 16-byte
  `{ is_some @0, value @8 }` rather than the ABI's AAPCS64 layout, so an
  optional crossing the boundary does not have the specified size or offsets.
  Decide whether this blocks the array milestone or follows it.
- `[T-014]` AOT endianness: canonical little-endian is now an obligation of the
  AOT backend (the interpreter materialises no multi-byte value as bytes), and it
  carries the ABI conformance test the item proposes.

**Release.** `Cargo.toml` is already at `0.2.0`, and the specifications record
`Snapshot: Lale v0.2.0`. The tag and audit obligations are listed in the
standing reminders above.

## Phase 3 — Value semantics, static storage, and the jagged lifecycle

**Goal.** Make ownership observable, cheap at module load, and correct for
nested (jagged) values.

**Current state.** `text` literals already lower to `ConstString` static data;
arrays and nested values do not. Move semantics for `return` and rvalue binding
are specified (§3.1.2) but not yet uniform.

**Work items.**

- Implement the **binding and linearity rules** on top of Phase 2's
  clone/move/destroy primitives: deep copy on `var a = b` / `var a = m[1]`, the
  `return` move, rvalue-binding move, and the moved-from linear check. Binding is
  asymmetric: `var a = f()` moves the rvalue, while `var a = b` and `var a = m[1]`
  deep-copy (§3.1.2, §4.2.7).
- Complete the ownership-provenance lifecycle started in Phase 2: classify
  static, stack, and heap storage; preserve provenance when an outer array is
  moved or grown; and transition a static- or stack-backed buffer to heap
  ownership when a resize requires a new buffer. Recursive destruction frees
  only heap-owned buffers.
- Fold global array initialisers to **static storage** — descriptors _and_ every
  payload, including nested buffers and `text`/`binary` bytes — so module load
  performs no allocation (§2.1.6). Extend the `ConstString` treatment to arrays
  and nested values.
- Implement the full **jagged-array lifecycle**: construction, indexing, copying,
  moving, resizing the outer array, and recursive destruction of nested arrays.
  An outer-array move must preserve the ownership metadata of its inner arrays.
- Implement array rendering (`write` and JSON `debug`) per §3.4.
- Land the §4.2.7 `lale.md` updates: the type notation, `.elements` /
  `.dimensions`, units, `grow` / `shrink`, value semantics, parameter passing
  (`copy`/`ref`/`readonly ref`), and the fill rewrite (`[fill with 42]` →
  `[fill 10 elements with 42]`). The `i32[10]` → `array of i32` example rewrites
  land with the type-spelling switch at the end of Phase 2.
- Land the fill value grammar (§4.2.13): `[fill 10 elements with 0]` states its
  own count; `[]` is the empty literal, `[0]` a one-element zero array.

**Exit criteria.**

- Copying, moving, and moved-from detection behave per §3.1.2; a global
  `array of text = ["alice", "bob"]` requires no runtime allocation.
- A global array that begins in static storage and is later resized transitions
  correctly to heap ownership, and destruction frees only heap buffers.
- A jagged array's outer move preserves its inner arrays' ownership; recursive
  destruction does not double-free or leak.
- Rendering matches §3.4 (empty rank-1 prints `[]`, one-element zero prints
  `[0]`).

## Phase 4 — Resizing and references (the safety-critical phase)

**Goal.** Land `grow`/`shrink` and the complete reference model together, so the
freeze and escape rules are sound from the start.

**Constraint.** This phase is atomic: `grow` / `shrink` cannot precede freeze
tracking (§4.1).

**Work items.**

- Add the **grammar and AST** this phase turns on (Phase 1 deliberately left them
  unparsed): the `ref to x` and `copy of x` expression forms (distinguished from
  the `ref`/`copy` parameter modifiers and the `X of T` type family), and the
  `grow` / `shrink` statements — `grow xs by n = init`, `shrink xs by n`, and the
  rectangular `grow dimension d of m by k` / `shrink dimension d of m by k`.
- Implement root-freeze and element-level freeze tracking (a `taken` mark per
  owning element or field), rejecting `grow`, `shrink`, and reassignment while a
  reference is live (§4.1, §8.1.2). Cover the distinct cases with tests:
  1. a reference to the array itself;
  2. a reference to a rectangular row or plane (into the original buffer);
  3. a reference to a jagged row;
  4. a reference to a nested array-valued element;
  5. a reference to a `text` / `binary` field;
  6. a reference to an `inline` field.
- Implement `grow` / `shrink` / `by` for rank-1 and rectangular arrays, with
  survivor moves, dropped-element destruction, and the zero-extent rules
  (§2.1.8). Rank-1 keeps amortised-append capacity; rectangular arrays have no
  spare capacity and always rebuild a compact buffer.
- Implement references for **arrays, `text`, and `binary`**: `ref of T`,
  `ref to x`, `readonly`, and the `copy` acknowledgement (§3.1.4). Reassigning a
  `text` / `binary` origin while a reference to it is live is rejected, exactly
  as for an array.
- Add reference-origin validation (reject `ref to` on rvalues, temporaries, and
  literals) and the `readonly` variance after `ref of T` is recognised.
- Implement the complete **escape checks** (§3.1.4, §8.1.2), not just document
  them. Reject all four: returning a reference to local storage; storing a
  reference to local storage in a global; returning a reference received as a
  parameter; storing a reference received as a parameter in a global. Apply the
  same checks when the referenced object is reached through fields or nested
  array elements.
- Implement global-reference eligibility as a separate whole-module analysis: a
  reference to a global is permitted only when the global is module-private and
  provably constant-shape, including nested sub-objects (§4.1, §8.1.2). This
  cannot be replaced by the per-function freeze checks.
- Land the `readonly` capability as declared, not inferred (§4.2.1): `readonly`
  denies writes **through the holder** and is not an immutability guarantee. Land
  the read-only-reference note (§4.2.2), keeping compiler-inferred read-only as
  an optimisation only.
- Document the escape rule in `lale.md` (§4.2.7).

**Exit criteria.**

- A `grow`/`shrink`/reassignment of an array or `text`/`binary` with a live
  reference is a compile error, across all six freeze cases.
- All four escape cases are rejected, including references reached through
  fields or nested elements.
- `ref to` rejects rvalues; a borrowable global and a non-borrowable global are
  distinguished correctly; Z3.18 (survivor-move) passes under a leak detector.

## Phase 5 — The FFI boundary (imported signatures)

**Goal.** Implement the C→Lale direction — imported signatures and return
handling — without depending on the `export C fn` work scheduled for Phase 7.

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
- The operator/diagnostic rename (§4.2.14) already landed with the Phase 2b
  switch; Phase 6 consumes `.elements` / `.dimensions` / `size of` in the migrated
  vector/matrix operations.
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

## Phase 7 — The `C` modifier and integration

**Goal.** Complete the export side, without blocking the Phase 5 import work.

**Work items.**

- Implement the `C` modifier — the export grammar and turning an `export C fn`
  symbol into a plain C name (§4.1). A C-ABI export must use C-compatible types
  only; a plain `export fn` (Lale-ABI) may use `array of T` parameters/returns.
  This completes the export half that Phase 5's imports did not require.
- Land the terminology note (§4.2.9): "reference", not "borrow" — the `ref` /
  `readonly` vocabulary, with the book metaphor, beside the pointer rules.

**Exit criteria.** An `export C fn` is callable from C by its plain name; the
import/export split is respected (Phase 5 landed without depending on this
phase).

## Deferred (not planned here)

Per the version plan (§6.2):

- **2.0.0:** ranged views (`view of T`, `xs[a to b]`), `readonly view`, view
  rendering, the view freeze rule, compiler-inferred read-only references,
  zero-copy + own at the FFI boundary, and `usize` / `isize`. (The grammar parses
  `view of T` from Phase 1 and reports "not implemented yet"; the functional view
  layer is 2.0.0.)
- **Later:** recoverable allocation failure (`may fail`), flexible
  `inline array of T of len elements` fields, `view of view of T`, and escaping
  references via provenance/lifetime analysis.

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

| Requirement                                  | Phase       | Subsystem                 | Verification                             | Gate  |
| -------------------------------------------- | ----------- | ------------------------- | ---------------------------------------- | ----- |
| `array of T` / rank prefix recognised        | 1           | parser, semantic          | parse + recognition test; grep checklist | Phase |
| Rectangular vs jagged distinction            | 1           | semantic                  | initialiser-shape tests                  | Phase |
| `ref of` / `view of` / `readonly` gated      | 1           | grammar, semantic         | gated-rejection tests                    | Phase |
| Bracket spellings removed atomically         | 2b (switch) | grammar, AST, IR          | build + migrated tests                   | Phase |
| Operator/diagnostic rename (§4.2.14)         | 2b (switch) | semantic, interpreter     | rename + `.elements` tests               | Phase |
| `array of T` reaches IR as a dynamic array   | 2b (switch) | IR, interpreter           | descriptor tests                         | Phase |
| `inline` field-only modifier                 | 1           | grammar, semantic         | context-rejection tests                  | Phase |
| Static extents preserved to IR               | 2           | IR, symbol, serialisation | extent round-trip test                   | Phase |
| Descriptor layout (rank-1 32 B, no capacity) | 2           | IR, ABI, interpreter      | offset/size tests                        | Phase |
| Aggregate layout (alignment, padding)        | 2           | IR, interpreter, FFI      | ABI layout tests                         | Phase |
| Ownership provenance (heap vs non-heap)      | 2           | interpreter, runtime      | mutation + destruction tests             | Phase |
| Clone/move/destroy of nested values          | 2           | IR, interpreter           | deep-copy vs descriptor-copy tests       | Phase |
| IR serialisation (`array<i32>`)              | 2           | IR                        | round-trip tests                         | Phase |
| Read-only descriptor fields                  | 2           | semantic                  | assignment-rejection tests               | Phase |
| Deep copy / move / moved-from                | 3           | semantic, IR              | copy/move tests                          | Phase |
| Static folding + static→heap transition      | 3           | IR, interpreter           | global mutation + leak test              | Phase |
| Jagged lifecycle (recursive ownership)       | 3           | interpreter               | nested-array move/destroy tests          | Phase |
| Fill grammar (§4.2.13)                       | 3           | grammar                   | fill-literal tests                       | Phase |
| Freeze tracking (six cases)                  | 4           | semantic                  | freeze-rejection tests                   | Phase |
| Reference-origin validation                  | 4           | semantic                  | rvalue-rejection tests                   | Phase |
| Escape checks (return/store local/param)     | 4           | semantic                  | escape-rejection tests                   | Phase |
| Global-reference eligibility                 | 4           | semantic                  | whole-module scan tests                  | Phase |
| `ref of text` / `ref of binary` + freeze     | 4           | semantic                  | text/binary freeze tests                 | Phase |
| `grow`/`shrink` behaviour (§2.1.8)           | 4           | semantic, interpreter     | survivor-move/zero-extent tests          | Phase |
| `ref to` / `copy of` creation                | 4           | grammar, semantic         | origin/rvalue tests                      | Phase |
| FFI boundary (pointer/count, no marshalling) | 5           | FFI                       | arity/type tests                         | Phase |
| FFI unit warning/error                       | 5           | unit analysis             | unit tests                               | Phase |
| FFI return forms + two zero rules            | 5           | FFI                       | return-form + pointer tests              | Phase |
| Return-type ownership (`copy` import-only)   | 5           | grammar, semantic         | return-grammar tests                     | Phase |
| Vector/matrix migration (no silent drops)    | 6           | semantic, IR, interpreter | full inventory tests                     | Phase |
| determinant/inverse bit-determinism          | 6           | interpreter               | P1 Tier C                                | Phase |
| `export C fn`                                | 7           | grammar, IR               | C-ABI test                               | Phase |

Also add tests for resizing **failure**: on a fatal allocation failure the old
value must not be corrupted before the abort, and surviving/removed elements
must be moved and destructed correctly even when the transfer is partial
(§4.2.4, Annex B).

## Risks

- **Silent array mis-recognition** (Phase 1) — the only gap that yields wrong
  compilation rather than a loud failure; hence the merged-PR grep checklist.
- **Source-language switch** (end of Phase 2) — removing the bracketed type
  spellings is a breaking, workspace-wide change; it must land with the descriptor
  and migrate every example, test, and standard-library use in one commit.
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
