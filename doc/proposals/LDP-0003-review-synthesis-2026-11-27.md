# LDP-0003 Review Synthesis — 2026-11-27

**Type.** Synthesis of three reviews: one independent implementation review (the
self-review, findings R1–R12) and two external reviews (findings E1–E7), plus a
follow-up cross-document consistency review (Section 11). This file is a
**review record**, not part of the design: it does not change LDP-0003, its
implementation plan, or the compiler.

**Subject.** [LDP-0003](LDP-0003-dynamic-arrays-and-views.md) (normative) and
[its implementation plan](LDP-0003-implementation-plan.md).

**Sources.** (1) AI self-review, findings R1–R12; (2) first external review,
findings E1–E4; (3) second external review, findings E5–E7; (4) follow-up
cross-document consistency review, Section 11. All dated 2026-11-27.

**Coverage.** Section 3 records the self-review findings, Section 8 the two
external reviews' findings (attributed to their reviewers), Section 9 the
combined release gates, and Section 11 the follow-up cross-document review.
The external findings are not merged into R1–R12.

**Baseline re-run for the self-review.** `cargo nextest run --workspace` — 4,015
passed, 0 failed (snapshot at the 2026-11-27 self-review; current counts are in
the plan annex _Current counts_ and the reviewer guide §9); `cargo test --workspace --doc` — 13 passed, 1 ignored;
`cargo clippy --workspace --all-targets -- -D warnings` — clean;
`cargo run --bin lale-validate` — 0 HIGH / 1 MEDIUM / 139 LOW (140);
`examples/complex.lale` plain and `--roundtrip` — both
`b370a8c7cffb7b3c28045df6d41dc7cbe5641a3e6e2448a2ba8c714f9b765ac7`.

**Status of the findings.** The self-review findings (R1–R12) are recorded only:
nothing was fixed in the review pass. Every R and E finding now has exactly one
owner — plan Phase 11, `TODO.md`, or the roadmap — and §10 classifies each as
**direct** (ready to implement) or **decision** (needs a direction from the
project owner first). The first review's four findings were already tracked;
the second review adds one new documentation nit (E7) and sharpens the scope of
E3 (E6), not a new defect. All findings of the three reviews and of the
follow-up cross-document review (Section 11) are now closed.

## 1. Method of the self-review

The self-review answered the three questions of the
[reviewer guide](LDP-0003-reviewer-guide.md):

1. **Design soundness** — read the normative sections §1–§3, the acceptance
   matrix §7, and the open-points record §8.
2. **Implementation match** — probed the compiler with small programs fed on
   standard input (`target/debug/lale run --no-color -`), and inspected the
   semantic analyzer and IR generator where a probe exposed a guard.
3. **Recorded differences** — compared each finding with the plan's annex
   (Categories 1–4) and with `TODO.md` to avoid re-reporting a known item.

The self-review probes deliberately targeted boundaries between rules, not the
mainstream paths the suite already covers. The full suite was re-run afterwards
to confirm that the findings are about untested edge cases, not regressions. The
two external reviews were document-based; §8 records their findings.

## 2. Summary

| #   | Finding                                                                                        | Scope                          | Severity   |
| --- | ---------------------------------------------------------------------------------------------- | ------------------------------ | ---------- |
| R1  | A `ref` parameter accepts an rvalue; the callee's writes are silently discarded                | general (array call path)      | High       |
| R2  | Per-function semantic state leaks into module scope (false errors, lost warning)               | general, surfaced by refs      | High       |
| R3  | Array index type is unchecked; a non-integer index is an ICE; integer width contradicts §2.1.4 | LDP-0003                       | High       |
| R4  | Assigning a non-optional value to an optional scalar silently clears it                        | general (optional, not arrays) | High       |
| R5  | `grow … by 0 elements filled with v` is accepted although §2.1.8 requires a compile error      | LDP-0003                       | Medium     |
| R6  | `ref` parameters of optional arrays are accepted but unspecified                               | LDP-0003                       | Medium-low |
| R7  | Three compile errors bypass the located diagnostic path                                        | general                        | Low-medium |
| R8  | `debug` of `.elements` / `.dimensions` drops the `<elements>` unit                             | LDP-0003                       | Low        |
| R9  | Inline zero-extent diagnostic renders the extent as `?`                                        | LDP-0003                       | Low        |
| R10 | A reference used only as a write handle is reported “unused”                                   | general                        | Low        |
| R11 | Documentation gaps and stale statements                                                        | docs                           | Low        |
| R12 | Matrix row → test traceability is not machine-checkable                                        | process                        | Low        |

The table covers the self-review findings (R1–R12). The external reviews'
findings (E1–E7) are recorded in §8; §9 classifies all findings by release gate.

## 3. Self-review findings (R1–R12)

### R1 — A `ref` parameter accepts an rvalue; the writes are silently discarded

**Severity.** High. **Scope.** General call checking; the array form is the
LDP-0003 surface.

**Reproduction.**

```lale
var g as array of i32 = [1, 2]
fn get() returns array of i32
    return g
end fn
fn bump(ref xs as array of i32) returns nothing
    xs[1] = 9
end fn
fn demo() returns nothing
    bump(get())
    write g[1]
end fn
demo()
```

**Observed.** The program compiles (only an unused-variable warning for the
parameter) and prints `1`. The `ref` parameter was bound to the temporary
returned by `get()`, so the write to `xs[1]` was discarded silently.

**Specification basis.** §3.1.1 (“`ref` parameter … aliases the caller's
storage”) and §3.1.4 (“`fn f(ref xs …)` passes the caller's array by reference …
element writes go to the caller's storage”). `ref to` correctly rejects a
temporary (§3.1.4, broadly tested); the `ref` **parameter** call path has no
equivalent addressability check.

**Scope note.** The scalar analogue is equally affected: `fn bump(ref x as
i32)` called as `bump(five())` where `five() returns i32` compiles. The semantic
call check only rejects a reference _value_ passed to a `ref` parameter
(`check_fn_call_param_units`), and never requires an addressable lvalue.

**Recommendation.** Require an addressable lvalue argument for a `ref`
parameter, reusing the `ref to` origin check (the analyzer already computes an
`lvalue_root_name` for `ref`-passed arguments in `invalidate_ref_passed_vars`).
Add positive/negative tests. Alternatively, define temporaries as legal and
document that writes are discarded; that contradicts the project's silent-error
policy.

### R2 — Per-function semantic state leaks into module scope

**Severity.** High (false rejections of valid programs; one lost safety
warning). **Scope.** General analysis; surfaced by the reference and array
rules.

**Reproductions.** All four are valid programs today.

1. A `ref` parameter name collides with a module-level array:

```lale
fn f(ref xs as array of i32) returns i32
    return xs[1]
end fn
var xs as array of i32 = [1, 2]
grow xs by [3]
```

Observed:

```text
semantic error: a `ref` parameter cannot resize the caller's array; pass an
owning binding or a `ref` and resize at the call site
```

The same `grow` is accepted if the parameter is renamed, or if the `grow`
appears **before** the function definition (analysis follows source order). The
same collision affects `shrink` and whole-array assignment (“… cannot be
rebound”).

2. A function-local reference freezes a module-level array of the same name:

```lale
fn f() returns i32
    var xs as array of i32 = [1, 2]
    var r as ref of array of i32 = ref to xs
    return r[1]
end fn
var xs as array of i32 = [3, 4]
grow xs by [5]
```

Observed: `cannot resize 'xs' while a reference to it is live`. The reference
died when `f` returned.

3. A global borrowed inside a function is frozen at module scope afterwards:

```lale
var g as array of i32 = [1, 2, 3]
fn f() returns i32
    var r as ref of array of i32 = ref to g
    return r[1]
end fn
grow g by [4]
```

Observed: the same false “reference to it is live” rejection.

4. An unchecked-optional warning is lost:

```lale
var o as i32? = 1 as i32
fn noop() returns nothing
    var x as i32 = 1
    write x
end fn
write value of o
```

Observed: no “`value of o` used without a visible `has value` check” warning.
Without the function, the warning appears.

**Root cause.** `visit_fn_def` clears the per-function analysis state at entry
(`analyzer.rs` 7976–7982: `local_owned_vars`, `frozen_roots`, `frozen_paths`,
`ref_params`, `flow`, and the flow stacks) but restores only
`array_var_extents` (8034) and `branch_only_vars` (8066) at exit. The remaining
fields keep the last function's state, so later module-level statements are
checked against a stale scope. `array_var_extents` already demonstrates the
correct save/restore pattern.

**Recommendation.** Save and restore every per-function field around the body
(or analyze top-level code in a separate pass), and add one regression per
symptom. This is a compiler bug independent of LDP-0003, but the array/reference
rules make it easy to trigger.

### R3 — Array index type is unchecked; a non-integer index is an ICE

**Severity.** High (user-triggerable internal compiler error).
**Scope.** LDP-0003 (`§2.1.4`).

**Reproduction.**

```lale
var xs as array of i32 = [10, 20]
var i as f64 = 1
write xs[i]
```

**Observed.** Exit code 1 with an internal compiler error:

```text
internal compiler error: IR generation error in generate_expr: compiler error: array index has non-integer type 'f64'
  (Rust: src/ir_gen.rs:1525)
```

The same occurs for `bool`, `text`, and `pointer` indices. `visit_array_index`
(`analyzer.rs` around 9925–9981) checks only that a literal is at least 1 and
that the number of indices does not exceed the array's depth; it never checks
the index expression's type. `index_value_as_i64` (`ir_gen.rs` around 18484)
returns a `Generic` error, which the IR entry point surfaces as an ICE.

**Second, independent issue.** Every integer width is accepted (`u32`, `i32`,
`i64`), while §2.1.4 states “An index and a loop counter are `u64`”. The
canonical fixture `examples/complex.lale` uses `loop var i as i32` and indexes
arrays with it, so the proposal's sentence contradicts the shipped example.
The unit rule is consistent: an index with any unit (even `<m>`) is accepted,
as §2.1.4 says.

**Recommendation.** Reject non-integer indices during semantic analysis with an
ordinary located diagnostic; decide whether integer widths are converted to the
descriptor width (then document the widening, including the signed case) or
restricted to `u64` (then migrate the example); make §2.1.4 state the chosen
rule.

### R4 — Assigning a non-optional value to an optional scalar silently clears it

**Severity.** High (silent wrong state). **Scope.** General optional typing;
not array-scoped.

**Reproduction.**

```lale
var o as i32? = 1 as i32
o = 5 as i32
write o has value
```

**Observed.** `false`. Also reproduced with an `i32` variable and with a
function returning `i32`. By contrast, `o = nothing` clears correctly,
`o = q` with another `i32?` copies correctly, and optional **array** assignment
is correct (`o = [3, 4]`, `o = a`). The defect is specific to a non-optional
right-hand side assigned to an optional **scalar**.

**Specification basis.** `lale.md` § Optional Types states that a value is
auto-wrapped when it initialises an optional (`var v as f64? = 42 as f64`);
assignment of a non-optional value is not specified. Either it should wrap
(consistent with initialisation) or it should be rejected; silently clearing
the optional is neither.

**Recommendation.** Treat as a general optional bug: file it, fix the assignment
lowering or reject the assignment, and add tests for both orders and for the
`ref`-parameter path (`fn f(ref x as i32?)` shows the same non-propagation).
It is adjacent to C3-2 but not caused by the array work.

### R5 — A statically zero `grow` fill is accepted

**Severity.** Medium (spec deviation; the resulting no-op is safe).
**Scope.** LDP-0003 (`§2.1.8`).

**Reproduction.**

```lale
var eval_count as i32 = 0
fn tick() returns i32
    eval_count += 1
    return 0
end fn
var xs as array of i32 = [1, 2]
grow xs by 0 elements filled with tick()
write eval_count
write xs.elements
```

**Observed.** The program is accepted; prints `0` and `2`. The fill is not
evaluated.

**Specification basis.** §2.1.8: “A **statically** zero amount is a compile
error — there is no element to fill.” Z1.03b pins the declaration case
(`of 0 elements filled with …`) and Z1.04 pins the _runtime_ zero case; no test
covers a literal zero in `grow` or `grow dimension`.

**Recommendation.** Implement the static-zero check for `grow` and
`grow dimension` (the declaration path already has the “nothing to fill”
diagnostic), or amend §2.1.8 to make a literal zero a documented no-op and
record the asymmetry with declarations. The first matches the earlier design
decision and the declaration rule.

### R6 — `ref` parameters of optional arrays are accepted but unspecified

**Severity.** Medium-low (unspecified surface; no observed unsafety).
**Scope.** LDP-0003 (`§2.1.2`, `§3.1.4`).

**Reproduction.**

```lale
fn f(ref xs as array of i32?) returns nothing
    when xs has value
        write (value of xs).elements
    end when
end fn
```

**Observed.** Compiles and runs. Presence tests and `value of` work. Whole
rebinding is rejected (an owning type), `value of` yields a copy and is not a
valid assignment target, and growing the payload through the parameter is not
expressible; no mutation path through the parameter was found, so it is
effectively read-only. §2.1.2 enumerates the positions where an optional array
is accepted (local/global declarations, by-value parameters, returns, struct
fields) and does not list `ref` parameters; §3.1.4 rejects
`ref of array of T?` because an absent optional has no descriptor. The
`ref` **modifier** on an optional array is therefore unspecified.

**Recommendation.** Either reject `ref` parameters of optional arrays
(consistent with the `ref of` rationale) or state their permitted operations.
The scalar form (`ref x as i32?`) has the same surface and is affected by R4.

### R7 — Three compile errors bypass the located diagnostic path

**Severity.** Low-medium (diagnostic consistency). **Scope.** General.

**Observed messages.** Each prints as `Error: "<text>"`, with no
`file:line:col` prefix, unlike every semantic error:

```text
Error: "nothing to fill: this shape creates zero elements, so `filled with` can never run; a zero-product declaration needs no initialiser (LDP-0003 §2.1.2)"
Error: "a uniform-fill clause (`filled with …`) is only valid in a `var` declaration, not in an `unsafe decl` (LDP-0003 §2.1.2)"
Error: "the element count is stated twice: the extent clause and the value list both give a count; drop the `of N elements` clause (LDP-0003 §2.1.10)"
```

**Cause.** These are returned as `Err(String)` while the AST is built (the
“nothing to fill” text originates in `src/ast/builder.rs` around line 832); the
top level prints the error without a source location. The tests assert only the
substring, so the presentation is unpinned.

**Recommendation.** Attach the declaration's location and use the ordinary
diagnostic path (or at least a consistent `file:line:col` prefix), and assert
the location in one test per message.

### R8 — `debug` of `.elements` / `.dimensions` drops the `<elements>` unit

**Severity.** Low (rendering only). **Scope.** LDP-0003 (`§2.1.3`).

**Observed.** In one program:

```lale
fn f() returns nothing
    var xs as array of i32 = [1, 2, 3]
    debug xs.dimensions
    var d as array of u64 = xs.dimensions
    debug d
    write #unit of xs.dimensions
    write #unit of d
end fn
f()
```

produces (source locations and timestamps omitted):

```text
DEBUG: xs.dimensions = {"type": "u64", "unit": "", "dimensions": [1], "values": [3]}
DEBUG: d = {"type": "u64", "unit": "elements", "dimensions": [1], "values": [3]}
<elements>
<elements>
```

`debug xs.elements` likewise prints `3 as u64` with no unit, while
`#unit of xs.elements` prints `<elements>`. The static type is correct: passing
`xs.elements` to a `u64 in <elements>` parameter works, and a declaration with a
wrong unit (`in <m>`) is rejected. `lale.md` (Introspection Operators) says both
properties carry `<elements>`.

**Recommendation.** Make the debug renderer use the member expression's unit,
and add a rendering assertion to the properties tests.

### R9 — Inline zero-extent diagnostic renders the extent as `?`

**Severity.** Low (diagnostic). **Scope.** LDP-0003 (`§3.2.1`).

**Reproduction.**

```lale
type S
    values as inline array of i32 of 0 elements
end type
fn f() returns nothing
    var s as S = S([])
end fn
f()
```

**Observed.**

```text
semantic error: an `inline` array extent must be a positive compile-time constant (LDP-0003 §3.2.1)
semantic error: inline field 'values' of 'S' declares ? elements, but the initialiser has shape 0
```

The second message should print `0`. The first is correct in behaviour, but
§3.2.1 says only “compile-time constant”, not “positive”; the implementation's
stricter rule (correct for a C array member) should be stated in the proposal.

**Recommendation.** Fix the rendering of the declared extent and add “positive”
to §3.2.1.

### R10 — A reference used only as a write handle is reported “unused”

**Severity.** Low (warning quality). **Scope.** General.

**Reproduction.**

```lale
fn f() returns nothing
    var xs as array of i32 = [1, 2]
    var r as ref of array of i32 = ref to xs
    r[1] = 9
    write xs[1]
end fn
f()
```

**Observed.** `Compile-time warning: Unused variable 'r'`. The warning fires
because the variable is never read, but the indexed write is a genuine use of
the handle; reporting it as unused is misleading. The same happens for a struct
variable mutated only through a field write.

**Recommendation.** Count a write through an indexed/field target as a use, or
reword the warning to “assigned but never read”.

### R11 — Documentation gaps and stale statements

**Severity.** Low. **Scope.** Documentation.

- `lale.md` (§ Resizing with `grow` and `shrink`) states the `[]` / `0` no-ops
  and the `nothing` skip, but omits §2.1.8's “a statically zero amount is a
  compile error” and “a runtime zero does not evaluate the fill”. Both are
  user-visible evaluation rules.
- §2.1.3 does not state `.rank`'s type or unit. The implementation returns
  `u64` unitless (`debug xs.rank` → `1 as u64`), while `.elements` and
  `.capacity` carry `<elements>`.
- §3.2.1 says the `inline` extent must be a compile-time constant; the
  implementation requires a **positive** constant.
- §2.1.7 says “There is no spare capacity (§2.1.7)”, a self-reference; the
  supporting rule is §2.1.3 / §6.1.1.
- Plan Phase 8f still says the “array, not list” note is “still outstanding”;
  the note is present in `lale.md` (line 688). The C2-4 stale-claims sweep did
  not include 8f.
- §6.2 lists the “count never changes” stack lowering under **Lale 1.0.0**,
  while the plan's Phase 9 is planned and the guide calls it best-effort and
  not part of the 1.0.0 contract. Reword the row (planned for 1.0.0,
  best-effort, may slip). (Second external review, E7.)

**Recommendation.** Apply these as a documentation pass; none changes code
behaviour.

### R12 — Matrix row → test traceability is not machine-checkable

**Severity.** Low (process). **Scope.** Acceptance matrix / tests.

**Observation.** `TODO.md` [T-038] states that every acceptance row has a
dedicated test. Many test functions carry the row ID only in a doc comment
(for example P1.02, M2.01–M2.06, F1.03), while others encode it in the function
name (`z1_06_…`). A script that extracts `fn <id>_` prefixes from `tests/`
therefore reported 50 of 89 IDs without a matching test-name prefix, although
the rows are genuinely covered (sampled: Z1.06, Z3.03, P1.02, M2.06, F1.03).

**Recommendation.** Add a row-ID-to-test table (or put the ID in every test
name, e.g. `p1_02_…`). This lets a reviewer verify the matrix mechanically
instead of trusting the prose claim.

## 4. Self-review areas verified without finding

These were exercised deliberately and behaved as specified:

- Declaration and fill surface; `[]` versus `[0]`; extent-clause + value-list
  rejection; `unsafe decl` restrictions (module scope, fill, owning elements);
  optional-array construction.
- Zero-extent semantics Z1–Z4 (sampled, including zero-check-before-product,
  runtime-zero no-eval, zero-extent rectangular resize, and exact bounds
  diagnostics).
- Copy/move/self-assignment; return of a local (move) versus a global (heap
  copy, global not moved-from); partial-failure cleanup tests.
- Reference rules: freeze on `grow`/`shrink`/reassignment, element-level
  freeze precision (another element may be written), transient references not
  freezing, `readonly` variance, `ref of array of T?` rejection, global-origin
  eligibility and its cross-function rejection, transitive escape through a
  struct.
- Rectangular growth and shrinkage in both value and clause forms, singleton
  omission, shape diagnostics, and zero-extent no-eval.
- Operators: element-wise `+ - % ⊘`, `/` rejection with the `⊘` fix, scalar
  multiplication in both orders, matrix × matrix/vector, `dot`, `cross`,
  `determinant`/`inverse`, and units (`<m⋅s>`, `<m²>`, runtime-extent unit
  rejection).
- Optional arrays (construction, equality with `nothing` in both orders,
  assignment and destruction) and C-ABI export type rules.
- `inline` bounds checking; `view of T` deferral message; `.dimensions`
  independence; `size of` units.
- Baseline: full suite, doctests, clippy, validator, example hash.

## 5. Limits of the evidence

- **One backend.** Cross-backend Tier C and the C-side linkage of an
  `export C fn` cannot be exercised (C4-6 / A-6 / A-7).
- **No C harness.** FFI import-return contracts were reviewed through their
  tests and the specification, not through a new C caller.
- **No performance measurement.** The §6 performance claims were not benchmarked.
- **Edge-case probing is sampling.** The absence of a finding in an area means
  the probes and the suite passed, not that every rule was exhaustively proven.
- **Probe-induced artifacts.** Probes read source from standard input, so
  diagnostics show `-` as the file name; this does not affect the findings.

## 6. Combined resolution order

No fixes were applied. The order below combines the self-review findings
(R1–R12) with the external findings (E1–E7); it reflects risk, not effort:

1. **T-055** and **T-054** — ownership violations: aliasing plus a leaked old
   field, and recursive destruction that frees only the first buffer. Both are
   already tracked and release-blocking.
2. **T-045** — dependency-module semantic diagnostics are dropped; the invalid
   escape is silently accepted across a module boundary (confirmed in §8).
3. **R1** (silent lost write) and **R3** (ICE) — correctness on ordinary
   mistakes; **R2** (state leak) — one localized root cause that fixes several
   false diagnostics and one lost warning.
4. **R4** (general optional bug) — file separately and fix; then **R5 / R6**
   (decide between implementing the rule and amending the proposal).
5. **R7–R12** — diagnostic and documentation cleanup; the external review's
   process recommendations (status table, ownership stress suite,
   module-boundary tests) sit alongside them.

## 7. Tracking classification

This table maps all findings to their single execution home. Release gates are
classified in §9; decision-vs-direct is classified in §10.

| Finding | Classification                   | Home                                         |
| ------- | -------------------------------- | -------------------------------------------- |
| R1      | General (array call path)        | Plan Phase 11.1 (decision D1)                |
| R2      | General compiler bug             | Plan Phase 11.2                              |
| R3      | Array-scoped (index typing)      | Plan Phase 11.3 (direct), 11.4 (decision D2) |
| R4      | General optional bug             | `TODO.md` [T-056] (decision D9; 1.0.0 gate)  |
| R5      | Array-scoped (grow static zero)  | Plan Phase 11.5 (decision D3)                |
| R6      | Array-scoped (optional `ref`)    | Plan Phase 11.6 (decision D4)                |
| R7      | Diagnostics (array-builder text) | Plan Phase 11.7                              |
| R8      | Array-scoped (debug rendering)   | Plan Phase 11.8                              |
| R9      | Array-scoped (inline diagnostic) | Plan Phase 11.9                              |
| R10     | General warning quality          | `TODO.md` [T-058]                            |
| R11     | Documentation                    | Plan Phase 11.10                             |
| R12     | Process                          | Plan Phase 11.11                             |

## 8. External review findings (2026-11-27)

Both external reviews were document-based: neither inspected the Rust source nor
executed the compiler. Their findings are recorded here, attributed, for the
combined record.

### 8.1 First external review (E1–E4)

The first review found four principal issues; all four were already tracked.

| ID  | External finding                                                                                                                                                  | Severity in that review | Status in this project                                                 |
| --- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------- | ---------------------------------------------------------------------- |
| E1  | **T-055** — struct-field assignment aliases a stored owning value and leaks the overwritten field                                                                 | P0 (High)               | Already in `TODO.md`; not re-reproduced in the self-review pass        |
| E2  | **T-054** — an enum text destructor frees only the first `text` of a struct-typed payload                                                                         | P0 (High)               | Already in `TODO.md`; not re-reproduced in the self-review pass        |
| E3  | **T-045** — a dependency module's semantic diagnostics are dropped, so escape/freeze/unit/element-type checks can be bypassed by moving code into a `use`d module | P0 (High)               | Already in `TODO.md`; independently reproduced in the self-review pass |
| E4  | AOT conformance and C-side linkage are unverified                                                                                                                 | Deferred verification   | C4-6 / A-6 / A-7; activates with the AOT backend                       |

**E1 and E2.** Both entries contain their own reproductions. E1 stores a value
read from ordinary storage into a struct field without copying it and does not
release the overwritten field; the field then aliases the source, and the old
allocation leaks. E2 assumes every owning variant payload field is a direct
`text`, so a struct payload with several `text` fields releases only the first.
Both matter to arrays of structs and to recursive destruction, and both are
release-blocking. This pass did not retest them.

**E3 confirmation.** A temporary two-module fixture (created and deleted) was
used. The dependency module exported a valid `fn ok() returns i32` and an
invalid `export fn leak() returns ref of array of i32` whose body returns
`ref to` a local array. The main module imported `ok` and wrote its result.

```lale
// bad.lale
export fn ok() returns i32
    return 1
end fn

export fn leak() returns ref of array of i32
    var xs as array of i32 = [1, 2]
    return ref to xs
end fn
```

```lale
// main.lale
use ok from local.bad
write ok()
```

The run printed `1` with no diagnostic: the dependency module's escape
diagnostic was dropped, exactly as T-045 records. Adding an invalid
`export C fn bad_array(xs as array of i32)` to the same module made the run fail
through the Phase 7 IR backstop with an unlocated
`Error: Generic("invalid builder state: …")` (the module path and line appear
only inside the message), which confirms T-045's statement that the C-ABI rules
are re-checked during IR generation while the other rules are not. This is a
language-safety bypass, not merely a general limitation.

**E4.** The external review agrees with the guide: the matrix is green on the
interpreter, but Tier C compares backends and the C-side linkage needs a native
caller. This is a verification obligation for the AOT backend, not a defect in
the array design.

### 8.2 Second external review (E5–E7)

The second review approves the design and the implementation _subject to three
conditions_: resolve T-055 and T-054 (or record them as explicit 1.0.0
deviations), resolve the T-045 interaction with §3.1.4/§8.1.2, and reword the
§6.2 stack-lowering row. It found no new defect. It is slightly more permissive
than the first review, which withheld implementation sign-off until the defects
are fixed; §9 keeps the same P0 gate because both reviews treat the same items
as blocking. Like the first review, it accepts §8.1.1's “no blocking decisions”
claim; R3 and R6 in this record remain as surface clarifications (index-width
wording; optional-array `ref` parameters), not design rejections.

| ID  | Contribution                                                                                                                   | Relation                                                 |
| --- | ------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------- |
| E5  | T-055/T-054: if a fix cannot land before sign-off, record them in the proposal as explicit 1.0.0 deviations from §3.1.1/§3.1.2 | Decision option for E1/E2; the release gate is unchanged |
| E6  | T-045 falsifies §8.1.2's “cross-call invalidation — closed by construction” claim across module boundaries                     | Extends E3; P0                                           |
| E7  | §6.2 lists the stack lowering under “Lale 1.0.0” although Phase 9 is planned, best-effort, and may slip                        | New documentation nit; added to R11                      |

**E5.** The alternative is a proposal amendment: if the defects cannot be fixed
before the review closes, state them as known 1.0.0 deviations from the
ownership table. That preserves the document's honesty, but it weakens the
normative guarantee, so it is a decision to take deliberately — not a reason to
let them ride as ordinary TODO items.

**E6.** §8.1.2 says: “The global case is closed separately: … a called function
— in this or another module — cannot resize it behind a live reference. No
cross-call analysis is needed.” The second review argues that T-045 falsifies
this across module boundaries: a dependency module's freeze/escape diagnostics
are dropped, so the “in this or another module” clause cannot be relied on as
written. The concrete global-resize-behind-a-live-reference scenario was not
reproduced in the self-review pass; the reproducible part is the escape bypass in E3.
Either way, the fix is the same: enforce the module diagnostics, or scope the
claim in §3.1.4/§8.1.2 and `lale.md` to single-module programs.

**E7.** The §6.2 row reads `"Count never changes" stack lowering (best-effort) |
Lale 1.0.0 | optimisation only; never a semantic promise`; the plan's Phase 9 is
planned and the guide calls it not part of the 1.0.0 contract. Reword the row to
“planned for 1.0.0, best-effort, never a semantic promise, may slip”.

**Corroboration.** The second review independently counts 27 annex items and 89
matrix rows, ratifies Categories 1–4, and finds no case where a 1.0.0 feature
silently depends on a deferred mechanism. It also accepts the “every row has a
dedicated test” claim; R12's point is that the row-to-test mapping is not
machine-checkable by name, not that the tests are missing.

**Already satisfied.** The second review recommends retiring the standalone
rationale notes already merged into §2.1.9–§2.1.13. §1 of the proposal states
that the earlier rationale document has been retired; the only residual stale
text is the plan's Phase 8f wording (R11).

### 8.3 Process recommendations (both reviews)

The first review recommended a compact implementation-status table near the top
of the plan, an ownership stress suite, module-boundary regression tests for
T-045, keeping the acceptance matrix as a permanent conformance suite, and an
ABI-stability contract (pointer width, alignment, endianness, padding, version
compatibility, allocator guarantees). The second review adds the §6.2 wording
(E7) and the metadata record on approval.

All of these are implemented (2026-11-27): the status table (Plan 11.14), the
ownership stress suite (11.15), the module-boundary tests (11.13), the
conformance suite (11.16), the ABI contract (11.17, D8 / [T-057]), the §6.2
wording (E7), and the metadata record (D7: `implemented: null` plus Status
notes, because the ranged-view layer is 2.0.0). The release-gating
classification is §9.

## 9. Release-gating classification

This applies the design-approval vs release-readiness distinction that both
external reviews call for. The gates are cumulative: a P0 item blocks release
sign-off; a P1 item must be resolved or explicitly waived; P2 items activate
with a future backend; P3 is backlog.

| Gate                  | Meaning                                                   | Items                                                                                                                                                                                                                                                                                                                                               |
| --------------------- | --------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Design approval       | Prevents approving the design direction                   | **None.** Both reviews approve the direction. R3's integer-width wording and R6's optional-array `ref` surface need a written decision, but neither rejects the design.                                                                                                                                                                             |
| Release sign-off — P0 | Prevents declaring the 1.0.0 implementation release-ready | **All closed 2026-11-27.** T-055, T-054, T-045, R1, R2, R3 (the ICE; the width decision is resolved as D2). R4 is closed by D9 (wrap). Both external reviews treat T-055/T-054/T-045 as P0; the second allows an explicit 1.0.0 deviation entry instead of a fix, which preserves honesty but weakens the ownership guarantee — the fix was chosen. |
| Release sign-off — P1 | Resolve before release or waive explicitly                | **All resolved 2026-11-27.** R3's width rule (D2), R5 (D3), R6 (D4), C4-7 / Phase 10 (compiler OOM robustness), the ABI-stability contract (D8 / [T-057]), the first external review's status table, module-boundary tests, and ownership stress suite.                                                                                             |
| Verification — P2     | Activates with the AOT backend; not a defect              | C4-6 / A-6 (Tier C), A-7 (C-side linkage), and native C interoperability.                                                                                                                                                                                                                                                                           |
| Backlog — P3          | Quality, diagnostics, performance; does not block release | ✅ R7–R12 (implemented 2026-11-27; plan Phase 11); ✅ Phase 9 stack lowering — implemented 2026-12-20 (best-effort optimisation, never a semantic promise; the accepted escape risk and its fail-closed mitigation are in the plan’s Risks section).                                                                                                |

**Deferred (tracked elsewhere).** Reference-liveness (`drop r`) and recoverable
allocation failure (`may fail`) are deferred to **1.1** and tracked in
`roadmap.md` §3.2.1 and `TODO.md` [T-038]. They are not review gates; the
conservative `taken` freeze and abort-only allocation are the 1.0.0 rules.

**Metadata implication.** The design gate is clear and the P0 gate closed on
2026-11-27, so the proposal's front matter now reads `status: accepted` with
the decided date (decision D7). `implemented` stays `null`: the proposal as a
whole includes the 2.0.0 view layer and plan Phases 9–10, so LDP-0001 §3.2
keeps it `accepted`; a trailing Status notes section records the 1.0.0
delivery. The earlier decision to leave metadata unchanged was reversed by the
user's approval of D7. The second review's request to retire standalone
rationale notes is satisfied (§1 of the proposal).

## 10. Decision vs direct implementation

Section 9 says _when_ an item blocks release. This section says _whether it can
be implemented now_ or needs a direction first, and where each item is tracked.
Each finding has exactly one execution home, so nothing is tracked twice.

### 10.1 The split

| Item     | Action                                                              | Kind                     | Home                                |
| -------- | ------------------------------------------------------------------- | ------------------------ | ----------------------------------- |
| R1       | Reject a temporary argument to a `ref` parameter (or document it)   | **Decision — D1**        | Plan Phase 11.1                     |
| R2       | Save/restore the per-function analyzer state                        | Direct                   | Plan Phase 11.2                     |
| R3a      | Reject a non-integer index with a located error                     | Direct                   | Plan Phase 11.3                     |
| R3b      | Choose and document the index-width rule                            | **Decision — D2**        | Plan Phase 11.4                     |
| R4       | Wrap, reject, or document a non-optional RHS to an optional scalar  | **Decision — D9**        | `TODO.md` [T-056] — 1.0.0 gate      |
| R5       | Make a statically zero `grow` fill an error (or document the no-op) | **Decision — D3**        | Plan Phase 11.5                     |
| R6       | Reject `ref` parameters of optional arrays (or specify them)        | **Decision — D4**        | Plan Phase 11.6                     |
| R7       | Give the three AST-builder errors a source location                 | Direct                   | Plan Phase 11.7                     |
| R8       | Render `.elements` / `.dimensions` with their unit                  | Direct                   | Plan Phase 11.8                     |
| R9       | Print the declared inline extent; state “positive” in §3.2.1        | Direct                   | Plan Phase 11.9                     |
| R10      | Count a write through a reference as a use                          | Direct                   | `TODO.md` [T-058]                   |
| R11 + E7 | Documentation pass, including the §6.2 stack-lowering row           | Direct                   | Plan Phase 11.10                    |
| R12      | Row-ID → test traceability table                                    | Direct                   | Plan Phase 11.11                    |
| E1/E2    | Fix T-054 and T-055 (or record 1.0.0 deviations)                    | **Decision — D5**        | `TODO.md` #11/#12; plan Phase 11.12 |
| E3/E6    | Enforce dependency-module diagnostics (or scope §8.1.2)             | **Decision — D6**        | `TODO.md` #15; plan Phase 11.13     |
| E4       | Cross-backend and C-linkage conformance                             | Deferred — P2            | Roadmap §3.2 deliverables 4, 5, 9   |
| Process  | Implementation-status table near the top of the plan                | Direct                   | Plan Phase 11.14                    |
| Process  | Ownership stress suite                                              | Direct                   | Plan Phase 11.15                    |
| Process  | Module-boundary regression tests                                    | Direct, after T-045      | Plan Phase 11.13                    |
| Process  | Keep the acceptance matrix as the conformance suite                 | Direct                   | Plan Phase 11.16                    |
| Process  | ABI layout and stability contract                                   | Direct + **Decision D8** | Plan Phase 11.17; `TODO.md` [T-057] |
| Metadata | Flip `draft` → `accepted`                                           | **Decision — D7**        | Release record                      |

### 10.2 Decisions (taken 2026-11-27)

Each decision states the recommended option, which the user approved in full.
The plan's decision register (Phase 11) adds the rejected alternative's
consequence, the files each option touches, and the implemented ruling.

| ID  | Question                                                                 | Recommendation                                                                                                                                                                  |
| --- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D1  | May a `ref` parameter bind a temporary?                                  | **No.** Require an addressable lvalue, reusing the `ref to` origin check; a temporary would silently discard every write (R1).                                                  |
| D2  | Which integer widths may index an array?                                 | **Any integer type**, with the subscript conversion documented and §2.1.4 amended; a `u64`-only rule forces casts through `examples/complex.lale` and every loop counter (R3b). |
| D3  | Is a statically zero `grow … filled with` an error?                      | **Yes.** Match the declaration’s “nothing to fill” rule; a runtime zero stays a no-op (R5).                                                                                     |
| D4  | Is `ref xs as array of T?` legal?                                        | **No.** Reject it for the same reason as `ref of array of T?`: an absent optional has no descriptor (R6).                                                                       |
| D5  | Fix T-054/T-055, or record 1.0.0 deviations?                             | **Fix.** Both violate the normative ownership table in normal execution (E1/E2).                                                                                                |
| D6  | Fix T-045, or scope §8.1.2 to single-module programs?                    | **Fix.** The confirmed escape bypass makes the “closed by construction” claim depend on source layout (E3/E6).                                                                  |
| D7  | When does the proposal leave `draft`?                                    | **After the P0 gate closes.** A design-approval note before then would separate design from release readiness, which §9 already does.                                           |
| D8  | Does 1.0.0 promise descriptor-layout stability across compiler versions? | **No cross-version promise.** Document the layout invariants for the emitting compiler; a promise needs a second implementation to test against ([T-057]).                      |
| D9  | Non-optional RHS to an optional scalar: wrap, reject, or document?       | **Wrap**, consistent with initialisation; “document the clear” is not defensible ([T-056]).                                                                                     |

### 10.3 Direct items

These are ready to implement without a decision: R2, R3a, R7, R8, R9, R11
(including E7), R12, the status table, the ownership stress suite, the
module-boundary tests (after T-045), the permanent conformance suite, and the
ABI layout documentation. R10 is direct and lives in `TODO.md` as [T-058].

### 10.4 Routing guarantee

Every finding in §2 and §8 appears in exactly one row of §10.1, and every
process recommendation in §8.3 appears in Phase 11.14–11.17. The P0 items keep
their §9 gate; a fix that is implemented does not change the gate until its
regression passes. No finding is left as prose only.

**Implementation status (2026-11-27).** All direct items are implemented and
their regressions pass, and all nine decisions (D1–D9) are implemented; the
plan's Phase 11 records the per-item status and the chosen rulings. The
ownership stress suite added by 11.15 found and fixed one further
partial-cleanup defect, pinned by its own test. Running the completed suite
then found two more field/payload-resolution defects — a field name resolved
by scanning every layout (H-10), and an enum destructor indexing the flat slot
with the variant-relative field index instead of reading the active variant
struct (H-11) — both fixed and pinned in the plan's annex. A string literal and
`copy of x` are the two explicit exceptions to D1's addressable-argument rule,
because a literal is static storage and `copy of` is the scratch-copy idiom.

## 11. Cross-document consistency review (2026-11-27)

After Phase 11 landed, the proposal, the implementation plan, `TODO.md`,
`roadmap.md`, `lale.md`, and `ARCHITECTURE.md` were re-read against each other
and against the implementation. The review introduced no design change; it
closed the remaining contradictions and stale statements in the document set.
The full resolution table is the plan's “Cross-document consistency review
(2026-11-27)” section.

| #       | Finding                                                                                                                                                            | Status                                                                                                                                   |
| ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- |
| 1.1     | `byte` documented and accepted as a subscript, but rejected in IR generation (internal compiler error).                                                            | ✅ Fixed: removed from the accepted subscript types (`is_integer_type_name`, proposal §2.1.4, `lale.md`); rejection test added.          |
| 1.2     | `ARCHITECTURE.md` §4.5.10 listed `a / b` for arrays; the `/` diagnostic had no copyable `a ⊘ b`.                                                                   | ✅ Fixed: table uses `a ⊘ b`; the diagnostics quote `a ⊘ b` (or the actual operands); tests added.                                       |
| 1.3     | Enum destructors indexed the flat slot against §4.7's variant-load rule.                                                                                           | ✅ Fixed as H-11 (annex).                                                                                                                |
| 2.1–2.5 | Proposal §4.2/§8.1.1/§8.1.3 stale wording; metadata and view-layer question status.                                                                                | ✅ Fixed: applied wording, through Phase 11, `implemented: null` + Status notes, §8.1.1 out-of-scope note.                               |
| 3       | Stale statuses in the plan, `TODO.md`, reviewer guide, and this synthesis.                                                                                         | ✅ Fixed: Phase 11.1 row, T-045/C4-2, C4-3 residuals, [T-038] Progress, T-040/T-044/T-056/T-057, guide index/test count, §9 P1/P2, §8.3. |
| 4       | `lale.md` gaps (read-only members, bounds messages, `unsafe decl`, fill deep-copy, zero-before-product, singleton-slice `grow`, temp-string leak, vector wording). | ✅ Fixed.                                                                                                                                |
| 5       | `ARCHITECTURE.md` stale (§5.9 FFI wrapper text, §4.8 example, §5.12 list form, IR format 2.0, §4.7 instructions, D1/D2/D9 rules).                                  | ✅ Fixed.                                                                                                                                |
| 6       | `roadmap.md` stale counts and vector wording.                                                                                                                      | ✅ Fixed.                                                                                                                                |
| 3(d)    | Phase 10 compiler-OOM robustness had not been started.                                                                                                             | ✅ Implemented (Phase 10; `compiler_oom_tests`; ARCHITECTURE §4.11).                                                                     |
| 3(e)    | Phase 9 stack lowering was planned, not implemented.                                                                                                               | ✅ Implemented 2026-12-20 (Phase 9; `stack_lowering_tests`; ARCHITECTURE §4.12).                                                         |

**Final state.** No finding of the three reviews or of this cross-document
review remains open. Phase 9 (best-effort stack lowering, never a semantic
promise) is implemented (2026-12-20; its accepted escape risk and fail-closed
mitigation are in the plan's Risks section). The remaining open items are the
intentionally deferred or backend-dependent ones: C4-6 / A-6 / A-7 (activate
with the AOT backend), `may fail` and reference-liveness (1.1), ranged views
(2.0.0), and the general `TODO.md` items transferred out of the array scope
(T-005, T-047, T-052, …).
