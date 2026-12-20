# LDP-0003 Reviewer Guide — Dynamic Arrays and Views

**Audience.** An external reviewer who knows compilers and language design but
not this project.

**Date.** 2026-11-27 (baseline counts updated 2026-12-20).

**Subject.** [LDP-0003](LDP-0003-dynamic-arrays-and-views.md) is the design
record and the **normative** document. Its
[implementation plan](LDP-0003-implementation-plan.md) is the record of how the
design was built and of every place where the two documents disagreed. This
guide is a map through both: what to read in which order, what is normative,
what evidence exists, and what is still open. It is not a substitute for the
documents.

## 1. The three questions to review

1. **Is the design sound?** Are `array of T`, the extent clause, the ownership
   rules, the reference model, and the operator set coherent and implementable?
   The normative answer is LDP-0003 §1–§3.
2. **Does the implementation match the design?** The evidence is the acceptance
   matrix (§7 of the proposal) and the phase records of the plan.
3. **Are the differences recorded and justified?** Every divergence found by the
   verification pass is in the annex of the
   [implementation plan](LDP-0003-implementation-plan.md), with its decision
   and, where applicable, the text that changed.

Out of scope for this review:

- The **2.0.0 layer** — ranged views (`view of T`, `xs[a to b]`), view
  rendering, the view freeze rule, compiler-inferred read-only references,
  zero-copy `own` at the FFI boundary, and `usize` / `isize`.
- **Recoverable allocation failure** (`may fail`), recorded in Annex B of the
  proposal and deferred.
- The **AOT backend**. It does not exist yet; two verification obligations
  depend on it (C4-6 below).

## 2. Reading order

| #   | Document                         | What it answers                                                                                        |
| --- | -------------------------------- | ------------------------------------------------------------------------------------------------------ |
| 1   | LDP-0003 §1–§3                   | The design: type, declaration, ownership, references, FFI, views, operators                            |
| 2   | LDP-0003 §4                      | The implementation boundary and the specification changes the design requires                          |
| 3   | LDP-0003 §7                      | The acceptance matrix — the fixtures every implementation claim must satisfy                           |
| 4   | LDP-0003 §8 and Annexes A–B      | Open design points, the resolved view-parameter question, fallible allocation                          |
| 5   | Implementation plan, phases 1–11 | What was built, in what order, with which verification at each landing                                 |
| 6   | Plan annex (categories 1–4)      | Every proposal/plan divergence, its decision, and the applied change                                   |
| 7   | `TODO.md` [T-038]                | The stable tracker, plus the two defects (T-054, T-055) found by the C4-3 probe, both fixed 2026-11-27 |
| 8   | This guide                       | Orientation and the limits of the evidence                                                             |

The plan is long because it is a phase log. A reviewer short on time can read
§7 of the proposal, the plan's annex, and §8 of this guide, and consult the
phase records only for the topic under review.

## 3. Normative versus tracking

- **LDP-0003 is normative.** Where the proposal and the plan disagree, the
  proposal wins — unless the plan's annex records a decision that _amended_ the
  proposal, in which case the annex quotes the applied change and the proposal
  is the updated text. The Category 2 and Category 3 entries are of this kind.
- **The plan is a historical record.** Each phase records the state at the
  moment it landed. Its test counts and `lale-validate` totals are snapshots of
  that increment. Current counts are in the plan's _Current counts_ and in §9
  below.
- **The plan's Codebase map is a starting point, not current architecture.** It
  describes the pre-Phase-1 state; for example, it lists `Vec2`/`Vec3`/`Vec4`
  and a 64-byte struct hardcode, both removed by Phase 6e and Phase 2.
- **The proposal's metadata is now `accepted`.** LDP-0003 was flipped from
  `status: draft` on 2026-11-27 (decision D7), with `decided` set to that date
  and `implemented` left `null`, after the P0 gate in synthesis §9 closed. The
  proposal as a whole includes the 2.0.0 view layer, so LDP-0001 §3.2 keeps it
  `accepted`; a trailing Status notes section records the 1.0.0 delivery. The
  flip is a release record, not a new design decision.

## 4. The acceptance matrix

§7.1 of the proposal defines three pass criteria, and every row of §7.2–§7.10
names one:

| Tier              | Criterion                                                                                                 |
| ----------------- | --------------------------------------------------------------------------------------------------------- |
| **A — exact**     | Integers, shapes, properties, classification, abort-vs-success, diagnostics — identical                   |
| **B — tolerance** | Floating-point results within relative tolerance `1e-12`                                                  |
| **C — bit-exact** | `determinant` / `inverse`, including the zero/non-zero singularity classification — bit-for-bit identical |

The groups are:

| Group | Subject                                           |
| ----- | ------------------------------------------------- |
| Z1    | Rank-1 zero semantics                             |
| Z2    | Rectangular zero-extent declarations              |
| Z3    | Zero-extent resizing and evaluation order         |
| Z4    | Zero-check-before-product and overflow guards     |
| M1    | Mathematics with zero-extent operands             |
| M2    | Static rejections                                 |
| P1    | Pivot selection and singularity (enforces Tier C) |
| F1    | Zero-extent cases at the FFI boundary             |
| D1    | Declaration and fill semantics                    |

§7.12 maps each group to the specification sections it exercises.

**Where the tests are.** The Z-group rows are in
`tests/runtime/ldp0003_zero_extent_tests.rs` (35 tests), with Z1.06 in
`tests/runtime/grow_shrink_tests.rs`; the M1 and P1 rows are in
`tests/runtime/array_operator_tests.rs`. The C4-3 regressions are in
`tests/runtime/dynamic_array_tests.rs`, the C4-8 regression in
`tests/runtime/struct_array_field_tests.rs`, and the resizing-failure tests in
`tests/runtime/grow_shrink_tests.rs`. `TODO.md` [T-038] records that every
acceptance row now has a dedicated test.

**One caveat about tiers.** A tier describes an agreement _between backends_.
Lale 1.0.0 has one backend (the interpreter), so each row is currently executed
against its stated expected value on that backend, and the cross-backend
comparison has no second side yet. This is C4-6 / A-6: an activation
obligation, not an array-design gap. Tier C's bit-determinism is already
enforced and checked within the interpreter.

## 5. Annex decision index

The annex has four categories. Its legend: **✅** resolved in general;
**☑** resolved _for this document_ by transfer (the issue stays open in its
`TODO.md` item); **⬜** open.

**Category 1 — the code deviated from an explicit proposal rule (all fixed):**

| ID  | Proposal rule (now enforced)                                         |
| --- | -------------------------------------------------------------------- |
| H-1 | `elements` / `dimensions` are type-directed properties, not reserved |
| H-2 | A module-level initialiser folds with no size cap                    |
| H-3 | Module load performs no allocation                                   |
| H-4 | A fill's static shape and unit survive for compile-time checks       |
| H-5 | A static zero extent may sit beside a runtime extent                 |
| H-6 | Reassigning `text` releases the old buffer                           |
| H-7 | A nested field path is a valid assignment target                     |
| H-8 | A rectangular bounds diagnostic lists every index and extent         |
| H-9 | A module-scope declaration in a loop body re-runs on every pass      |

**Category 2 — the proposal was internally inconsistent (all resolved).**
C2-1 restated Z2.03 in the list form `index=[1, 1], dimensions=[3, 0]` and fixed
the diagnostic separator; C2-2 moved the unit after the fill clause in the
proposal, `lale.md`, and the surface table; C2-3 recorded that
`#unit of <expression>` works and added a test; C2-4 restated nine stale claims
in place; C2-5 corrected the M-1 record, since all five property names are
usable as field names.

**Category 3 — the proposal was silent and the plan had added a rule (all
ratified).** C3-1 a module-level `unsafe decl` needs a zero-product shape;
C3-2 optional arrays (`array of T?`) are specified in §2.1.2 and §3.1.2;
C3-3 the element-wise set is `+`, `-`, `%`, and `⊘`, while `/` is scalar-only;
C3-4 an enum variant payload follows the ordinary copy/move/destroy rules;
C3-5 the C-ABI type enumeration is published in §3.3 and points at
`ABI_SPECIFICATION.md §4` for layout.

**Category 4 — known limitations:**

| ID   | Outcome                                                                                                                                           |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| C4-1 | ☑ → [T-047] — reciprocal units cannot be written (general unit grammar)                                                                           |
| C4-2 | ✅ fixed (Phase 11.13) — dependency-module semantic diagnostics are reported against that module's path                                           |
| C4-3 | ✅ fixed 2026-11-27; residuals [T-054] and [T-055] fixed too                                                                                      |
| C4-4 | ☑ → [T-005] — an integer `^` stays on the runtime path                                                                                            |
| C4-5 | ☑ → [T-052] — a member read of a constant struct/enum global does not fold                                                                        |
| C4-6 | ⬜ open — Tier C and the C-side linkage activate with the AOT backend (A-6, A-7)                                                                  |
| C4-7 | ✅ implemented (Phase 10) — a compiler OOM prints a clear message and exits 1; no fold-size cap; a future limit must be a loud compile-time error |
| C4-8 | ✅ fixed — the memory model flattens nested structs, so a nested `inline` write reaches origin                                                    |

## 6. Worked example: what "resolved" means — C4-3

C4-3 began as a narrow recorded limitation: “an `Optional(text)` element copy
bypasses the checked leaf under `--alloc-fail-at`.” Probing it changed the
picture:

- Optional element types have **no spelling** in 1.0.0, so the literal
  “`Optional(text)` element” cannot occur.
- The reachable shape is an `Optional(text)` **field of a struct** that is
  copied — and the same leak happens with no optional and no array at all: a
  struct with two `text` fields copied by value abandoned the first field when
  the second copy failed.
- The cause was the copy dispatch. A type that owned only `text` / `binary` /
  optional payloads (no dynamic array) lowered its whole copy to the
  interpreter's `DeepCopy`, which has no compiled failure branch. Even the
  compiled struct copy did not track the fields it had already built.

The fix now copies **any** owning optional through a checked path, records each
completed value in a cleanup frame (`CopyCleanup::Elements` /
`CopyCleanup::Value`), releases frames innermost-first on failure, carries the
frames through expression-level copies, and dispatches on
`type_owns_heap_data` instead of `type_owns_dynamic_array`. Twelve tests in
`tests/runtime/dynamic_array_tests.rs` pin the behavior, and three resizing
tests pin that a fatal allocation failure leaves the old array intact.

The probe also found two _different_ defects, which is why “resolved” is not
the same as “no follow-up”: the enum **text destructor** leaked one buffer when
a variant payload is a struct with more than one `text` field ([T-054]), and a
struct-field assignment from a stored value aliased the source instead of
copying it, leaking the overwritten field ([T-055]). Both were ordinary
`TODO.md` items rather than array-design questions, and **both are fixed**
(2026-11-27, decision D5); the fixes and their regression tests are recorded in
`TODO.md` and in the plan's Phase 11.12.

The lesson for a reviewer: in this plan, a limitation entry is a hypothesis
until it is probed. A “✅ Resolved” entry cites the change and the regression
test; a “☑” entry means the array document is done with the question but the
language still has the issue, with a numbered `TODO.md` owner.

## 7. Phase 9 — implemented (best-effort stack lowering)

Phase 9 implements §6.1.3's “count never changes” **stack lowering**: when a
function-local array's element count is provably constant and its data pointer
cannot escape the frame, keep the descriptor but place the element buffer in a
fixed frame slot instead of the heap. The observable value is identical; only
the storage changes. It is implemented (2026-12-20; `ARCHITECTURE.md` §4.12,
`tests/runtime/stack_lowering_tests.rs`).

Three things a reviewer should know:

1. **It is best-effort and never a semantic promise.** A missed case simply
   keeps the array on the heap. No program's meaning depends on it.
2. **The heap remains the default.** `TODO.md` [T-038] marks Phase 9 `✅`; the
   analyzer clears `variables.stack_lowerable` on every resize, whole-variable
   write, or escaping use (element writes to the lowered array itself keep the
   slot), IR generation re-checks eligibility and fails closed to the heap, and
   every de-optimisation route has a fixture (including copies, which keep the
   heap in this increment).
3. **The return path is a precondition.** The current return path _moves_ a
   local's payload, so §6.1.3's “a return materialises a heap copy” assumption
   is not relied on: a local that may be returned disables the lowering. The
   escape check fails closed.

The optimisation is not part of the 1.0.0 language contract. Its accepted risk
entry is in the plan's Risks section; the tests assert that every
de-optimisation route keeps the heap form and that observable behavior does not
change.

A second 1.0.0 phase, **Phase 10**, is compiler robustness rather than
an array semantic: a failed compiler allocation prints a clear out-of-memory
message (naming the fold phase when applicable) and exits with status `1`; the
language keeps no size cap. It is implemented (`src/compiler_oom.rs`,
`tests/tooling/compiler_oom_tests.rs`, `ARCHITECTURE.md` §4.11) and listed in §8.

A third planned 1.0.0 phase, **Phase 11**, was the review follow-up. Its items
were classified **direct** (ready to implement) or **decision** (needed a
direction first), with a decision register D1–D9. The split and the
recommendations are in the synthesis §10; the work items and their implemented
rulings are in the plan's Phase 11. All direct items and all nine decisions are
implemented (2026-11-27).

## 8. Open items after this review

The table lists what a reviewer could still find **open**. Closed rows are
marked ✅ and kept for the record.

| Item               | Nature                                                                                                                                                                 | Activation / owner                                                      |
| ------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| C4-6 / A-6         | Tier C is unverified until a second backend exists                                                                                                                     | roadmap §3.2 deliverables 5 (AOT) and 9 (conformance suite)             |
| C4-6 / A-7         | `export C fn`'s C-side linkage is structural only                                                                                                                      | roadmap §3.2 deliverable 4 (C callback ABI under AOT)                   |
| ✅ C4-7 / Phase 10 | A compiler allocation failure prints a clear message and exits 1; no language size cap                                                                                 | Implemented (2026-11-27); `ARCHITECTURE.md` §4.11                       |
| ✅ Phase 9         | Best-effort “count never changes” stack lowering; never a semantic promise                                                                                             | Implemented 2026-12-20; `stack_lowering_tests`, `ARCHITECTURE.md` §4.12 |
| T-005              | An integer `^` runs in floating point, so it cannot fold                                                                                                               | `TODO.md`; general language issue                                       |
| T-047              | Reciprocal units cannot be written                                                                                                                                     | `TODO.md`; general unit grammar                                         |
| T-052              | A member read of a constant struct/enum global does not fold                                                                                                           | `TODO.md`; general constant-folding issue                               |
| ✅ R1–R12          | Array-scoped review findings, diagnostics, rendering, documentation, traceability                                                                                      | Implemented 2026-11-27; plan Phase 11                                   |
| ✅ D1–D9           | Decisions on the `ref` temporary, index width, static-zero grow, optional-array `ref`, ownership defects, module diagnostics, metadata, ABI scope, optional assignment | Implemented 2026-11-27; plan Phase 11 register                          |
| ✅ T-045           | A dependency module's semantic diagnostics are dropped                                                                                                                 | Fixed; each module's diagnostics are reported against its path          |
| ✅ T-054, T-055    | Enum text-destructor leak; struct-field aliasing and old-field leak                                                                                                    | Fixed; independent of the array design                                  |
| ✅ T-056, T-057    | Optional-assignment clearing; descriptor layout stability                                                                                                              | Fixed (D9 wrap; D8 version-scoped layout)                               |
| ✅ T-058           | A write through a reference or field is reported “unused”                                                                                                              | Fixed (R10)                                                             |

Deferred by design (1.1 or later, not review findings): `may fail` and
reference-liveness (`drop r`). Deferred to 2.0.0: ranged views, `readonly view`,
view rendering, the view freeze rule, zero-copy `own`, `view of view of T`,
flexible `inline` fields, and provenance-based escaping references.

The full decision-vs-direct split, with a recommendation per decision, is the
synthesis §10.

## 9. How to verify the evidence

From the repository root:

```bash
cargo build --workspace
cargo nextest run --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --doc
cargo run --bin lale-validate
```

Recorded baseline at 2026-12-20:

| Check           | Result                                                           |
| --------------- | ---------------------------------------------------------------- |
| `cargo nextest` | 4,063 passed, 0 skipped (workspace; 4,062 in the `lale` package) |
| clippy          | clean, `-D warnings`                                             |
| doctests        | 13 passed, 1 ignored                                             |
| `lale-validate` | 0 HIGH / 1 MEDIUM / 139 LOW (140)                                |
| example hash    | `b370a8c7…ac7`, plain and `--roundtrip`                          |

The §4 acceptance matrix is the **permanent conformance suite**, not a
one-time review artifact. Every row's fixture is a test; the row ID appears in
the test's name or its doc comment, and `TODO.md` [T-038] carries the row-ID →
test table. A future backend runs the same fixtures, and a divergence is
reported against the row ID.

The showcase example is the byte-identical regression fixture:

```bash
cargo run --quiet -- run examples/complex.lale | shasum -a 256
cargo run --quiet -- run --roundtrip examples/complex.lale | shasum -a 256
```

Both must print
`b370a8c7cffb7b3c28045df6d41dc7cbe5641a3e6e2448a2ba8c714f9b765ac7`.

`examples/complex.lale` deliberately reports `HEAP LEAK: 3 allocation(s)` in
debug mode: three temporary strings are passed straight to `openFile` /
`writeFile`, and a temporary argument is not auto-freed (the example explains
this and points at `ARCHITECTURE.md` §5.14a/§5.14b). The report is Lale's leak
detector working, not an array defect.

## 10. Limits of the evidence

- **Test counts in the phase narratives are snapshots.** They state the count at
  that landing, not today's count. The plan's header says so; the current count
  is in its _Current counts_ and in §9.
- **Tier C is unverified by definition.** It compares backends, and only one
  exists (C4-6). Do not read the green matrix as cross-backend agreement.
- **The green matrix means the recorded fixtures pass.** Every row has a
  dedicated test (per [T-038]); a reviewer who wants stronger evidence should
  re-run the fixture files, not trust the aggregate suite count.
- **`--alloc-fail-at` is a hidden, test-only flag.** It is not part of the user
  interface; the leak/cleanup tests use it to force failure at a chosen
  allocation.

- **One backend, one memory model.** Behaviour is verified on the interpreter.
  AOT consistency is a design obligation, not a measured fact.

[T-005]: ../TODO.md
[T-038]: ../TODO.md
[T-047]: ../TODO.md
[T-052]: ../TODO.md
[T-054]: ../TODO.md
[T-055]: ../TODO.md
