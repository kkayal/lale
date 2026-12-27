---
number: LDP-0006
title: Array Traversal Form of the Loop Construct
status: rejected
scope: language
milestone: 1.0.0
author: Kağan Kayal
decided-by: Kağan Kayal
created: 2026-12-06
decided: 2026-12-27
implemented:
supersedes:
superseded-by:
docs-touched: []
---

# Array Traversal Form of the Loop Construct

> **Terminology:** Terms in this record follow the [Lale Terminology](../terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the terms used here — variable, binding, storage slot, origin, descriptor, reference, copy, and move — read it. The terminology guide is non-normative for language rules; this record defines the rules.

## 1. Objective

Lale's loop construct today has a counted form for traversing arrays, specified
by LDP-0013 as the standard idiom:

```lale
loop var i as u64 from 1 to xs.elements
    ...
end loop
```

This form is explicit and efficient, but it forces the programmer to manage a
counter, remember the base (1-based), and index into the array (`xs[i]`) to reach
the element. LDP-0005 introduced a traversal form for lexicons —
`loop over lex with key and val` — which names the traversal directly, infers
the bound roles, and needs no counter management. The objective of this proposal
is to give **one-dimensional arrays** the same direct traversal form, completing
the symmetric pair:

```lale
loop over myArr with i and val
```

so that the two container kinds of the core language share one loop mental model
(position/element and key/value role pairs), a reader can traverse either
container without reading its internals, and the common bug sources of counted
loops (off-by-one, wrong bound, forgotten `end loop`) disappear for the
common element-reading traversal case.

This proposal is a **follow-up extracted from LDP-0005**, where the array form
was deliberately excluded from that record's scope (LDP-0005 §8, O3). It decides
the questions LDP-0005 deferred: the array form's basis, the counter's unit,
and its documentation alignment with LDP-0013.

## 2. Definition

The loop construct gains an array traversal form:

```lale
loop over myArr with i and val
    ...
end loop
```

- `over` is the preposition of the traversal form, shared with the lexicon loop
  (LDP-0005 §2.3).
- `with` introduces exactly two loop variables: **position first, element second**,
  mirroring key-before-value in the lexicon form.
- **Roles:** the first loop variable is the position of the element within the
  array; the second is the element itself.
- **Basis:** the position is **1-based**, matching the counted idiom of
  LDP-0013 (`from 1 to xs.elements`). One convention across all array
  positioning.
- **Types are inferred from the array's type:** for `array of i32`, the element
  variable is `i32`; for `array of f64 in <K>`, it is `f64 in <K>` (the ordinary
  unit-inference rule, `lale.md` § Unit Inference).
- **Unit of the position variable:** it carries the `<elements>` unit, exactly
  as the counted form's counter does per LDP-0013 (a binding without a declared
  unit takes the unit of its value's context; positions are counts of elements).
  The position variable is therefore type-compatible with the counted form's
  counter and with `.elements`.
- The loop visits positions in ascending order, 1 through `.elements`, so the
  traversal order is the array's positional order and needs no separate
  guarantee clause.
- **The two loop-variable names are freely chosen identifiers, not grammar
  words** — `loop over xs with pos and sample` is exactly as valid; the
  spellings `i` and `val` throughout this document are reading conventions.
  Only the _order_ of the roles (position first, element second) is fixed.
- **Scoping: the loop variables have no loop-specific scope.** They are ordinary
  variables under Lale's two variable scopes (consistent with LDP-0005 §2.3).
  A loop-variable name that is already defined in the applicable scope produces
  the compiler's ordinary already-defined-variable diagnostic; there is no
  shadowing and no loop-local namespace.

Allowed shorthand for the element-only case, documented as such:

```lale
loop over myArr with val
```

binds only the element; the position is not named. There is **no** shorthand
binding the position without the element (`with` followed by a single position
variable alone is not part of this design; the counted form already serves the
position-without-element use case).

## 3. Semantics

### 3.1 Relation to the counted form

The traversal form is defined as an **addition**, not a replacement. The counted
form `loop var i as u64 from 1 to xs.elements` remains fully valid and remains
the appropriate tool when the traversal needs custom bounds, steps, or mutation
patterns. Equivalence for the standard case:

```lale
loop over xs with i and val                # traversal form
    ...
end loop

loop var i as u64 from 1 to xs.elements    # counted form, manually bound
    var val as i32 = xs[i]
    ...
end loop
```

Both visit the same elements in the same order; the traversal form simply
performs the binding and the bounds-checking for the programmer. Because the
element variable is a copy of `xs[i]`, element writes inside the body use
`xs[i] = …` in both forms and have the same effect (§3.2).

### 3.2 Mutation during traversal

The traversal form is not read-only on the array as a whole; it differs from
the counted form only in how the loop variables are bound.

- **Writing through the element variable is not part of this proposal.** The
  element variable is bound as a per-iteration copy of `xs[i]`, so assigning to
  `val` changes only the copy and never writes the array. To change the element
  at the current position, write the array itself (`xs[i] = …`).
- **Overwriting elements at existing positions is permitted.** Each iteration
  binds the element variable from the current `xs[i]` at the start of the
  iteration; a store to position `j` through `xs[j] = …` (or a write through a
  reference to the element slot) is an ordinary element write. A write to a
  position the loop has not reached yet is observed when the loop reaches it; a
  write to the current or an earlier position has no effect on the already-bound
  copy. This is the same behaviour as the counted form of §3.1, and it does not
  change `.elements`.
- **Resizing or replacing the traversed array is prohibited** during traversal:
  `grow`, `shrink`, whole-array reassignment (`xs = other`), replacing its
  containing slot or container, or rebinding a reference receiver. These
  operations change the descriptor or `.elements` and are the only operations
  that invalidate an active traversal. Enforcement is the static
  traversal-validity analysis resolved in O1 (mirroring LDP-0005 §3.5): a direct
  resize or replacement inside the traversal is a compile-time error, and a call
  is rejected unless its reachable call graph provably cannot resize or replace
  the traversed array. No runtime mechanism participates and the array
  descriptor is unchanged. (LDP-0013 §3.1.1 already forbids resizing and
  whole-origin replacement through a reference, so the interprocedural path is
  mainly a global or other owning binding the callee can reach.)

### 3.3 Ownership and scope

- This proposal covers **owned rank-1 arrays** (`array of T`) only. The
  traversal form takes no new reference: the loop reads and overwrites elements
  under the array's existing access rules.
- Traversal over `view of array of T` and `readonly view of array of T` is
  **deferred** to the view milestone (LDP-0013 defers ranged views to 2.0.0).
  When views land, traversal over a view iterates the view's extent and yields
  the viewed elements, with no new ownership semantics; that extension is
  additive.
- Multidimensional and jagged arrays remain out of scope (§6).

## 4. Implementation Boundary

- Touched: the loop construct (accepting an array operand, inferring the two
  loop-variable types and their units from the array's type); the type checker
  (loop-variable inference including `<elements>` and value units,
  already-defined-variable diagnostics for loop-variable names, and the static
  traversal-validity analysis of O1); the interpreter and AOT code generator
  (lowering to the equivalent of the counted form, or to a direct traversal when
  profitable — observable behaviour must be identical).
- Not touched: the counted loop form (unchanged, still canonical for custom
  bounds and steps); array types, descriptors, and their ownership model
  (LDP-0013's territory); the lexicon loop (LDP-0005 §2.3 — this proposal only
  mirrors its naming); views' internal machinery and view traversal (deferred,
  §3.3); the variable scoping rules (loop variables use them unchanged; no new
  scope is introduced).
- The lowering is permitted to reuse the counted form's bounds logic, so no
  second bounds-checking implementation is required.

## 5. Alternatives Considered

| Alternative                                                                    | Outcome                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep the counted form only; no array traversal syntax                          | Rejected. It leaves lexicons and arrays with asymmetric loop forms, and keeps off-by-one and bound-management bugs in the most common element-reading case. The two-container symmetry (`key`/`val` and `i`/`val` role pairs) is a teaching asset LDP-0005 deliberately anticipated.                                                                                                                              |
| Replace the counted form with the traversal form                               | Rejected. The counted form is needed for custom bounds, steps, position arithmetic, and writes through an explicitly bound element variable; LDP-0013's idiom is established in existing code and documentation. Addition, not replacement (§3.1).                                                                                                                                                                |
| 0-based position                                                               | Rejected. LDP-0013's counted idiom is 1-based (`from 1 to xs.elements`); introducing a 0-based parallel position would create exactly the off-by-one confusion between the two forms that this proposal exists to remove. One convention everywhere.                                                                                                                                                              |
| Position variable without the `<elements>` unit (plain `u64`)                  | Rejected. The counted form's counter carries `<elements>` by unit inference; the traversal form's position variable must be interchangeable with it and with `.elements`, or unit-checked code mixing the two forms would fail.                                                                                                                                                                                   |
| Other binders: `each val`, bare `val`, `for`-style `in`                        | Rejected in favour of uniform `with`. One binder word across arrays and lexicons teaches once; `each` and `in` would add keywords and fragment the loop grammar.                                                                                                                                                                                                                                                  |
| `with val` as the only array form (no position)                                | Rejected as primary, retained as shorthand. The full form mirrors the lexicon skeleton and names both roles; the element-only case is common enough to warrant the contraction.                                                                                                                                                                                                                                   |
| Fixed loop-variable names (`i`, `val`) as grammar words                        | Rejected, consistent with LDP-0005: the names after `with` are freely chosen identifiers; fixing them would waste two words of the identifier space as pseudo-keywords. Only the _order_ of the roles (position first, element second) is fixed.                                                                                                                                                                  |
| Forbid overwriting elements during traversal (read-only traversal form)        | Rejected. Arrays have no insert-vs-overwrite undecidability (the lexicon reason for rejecting assignment in LDP-0005 §3.5): `xs[i] = v` is always an overwrite at an existing position and cannot change `.elements`. Forbidding it would make the traversal form stricter than the counted form it is defined to be equivalent to. Only resize and whole-array replacement invalidate an array traversal (§3.2). |
| A loop-specific scope (loop-local variables, shadowing) for the loop variables | Rejected, consistent with LDP-0005 §2.3: loop variables are ordinary variables under Lale's two variable scopes; a name already defined in the applicable scope produces the ordinary already-defined-variable diagnostic. A third, loop-local scoping rule would be exactly the kind of special case Lale avoids.                                                                                                |
| Iterator objects or an `entries()` API                                         | Rejected, for the same reasons recorded in LDP-0005: exposes machinery, needs protocols, buys nothing for a language whose arrays are already indexable.                                                                                                                                                                                                                                                          |

## 6. Consequences

- What becomes easier: traversal of arrays without counter management; one loop
  mental model across both core containers; fewer off-by-one opportunities in
  the most common array operation; tutorial code that reads like English ("loop
  over the samples with position and value"); loop variables named to fit the
  program's domain vocabulary.
- What becomes harder: the loop construct now has two traversal forms and a
  counted form; the grammar must keep them unambiguous (an array operand
  selects the array roles, a lexicon operand the lexicon roles — the operand's
  type decides, as with dot access in LDP-0005 §2.2).
- What becomes impossible (or postponed): writing through the element variable
  (stays with the counted form), position-only binding without an element
  (stays with the counted form), custom bounds or stepping in the traversal
  form (stays with the counted form), resizing or replacing the traversed array
  inside its own traversal (compile-time error, §3.2). View traversal is
  deferred to the view milestone (§3.3). Multidimensional and jagged arrays are
  explicitly out of scope (they belong to LDP-0013's domain and have their own
  established loop-per-dimension idiom).
- Documentation consequence: LDP-0013, `lale.md`, and `ARCHITECTURE.md` must
  present the two array loop forms side by side — traversal form as the default
  read pattern, counted form as the general instrument — so a single canonical
  story exists (the reason this proposal lists all three in `docs-touched`).

## 6a. Brief Note on Scope Discipline

This proposal specifies only the array traversal form. It does not modify the
lexicon loop, does not introduce iterators or pair types, and does not change
array types or views. It exists because LDP-0005 §8 O3 demanded a disposition,
and the honest disposition was "wanted, but belonging to its own record".

## 7. Acceptance Criteria

These criteria apply to owned rank-1 arrays; view traversal is deferred (§3.3).

1. `loop over myArr with i and val` visits every element exactly once, in
   ascending positional order, for arrays of length 0, 1, and N (N > 1).
2. The first iteration binds the position variable to the first position
   (1-based) and the last to `.elements`; on an empty array, the body executes
   zero times.
3. For `array of i32`, the element variable is `i32`; for `array of f64 in <K>`,
   it is `f64 in <K>`; assigning it to a mistyped or unit-mismatched variable is
   a compile-time error.
4. The position variable carries the `<elements>` unit and is interchangeable
   with the counted form's counter and with `.elements` in unit-checked
   expressions (e.g. `var k as u64 in <elements> = i` compiles; a bare `u64`
   arithmetic mix that would violate the unit rules does not).
5. The two loop-variable names are ordinary identifiers chosen by the
   programmer: `loop over xs with pos and sample` compiles and behaves
   identically to the `i`/`val` spelling, with `pos` typed as the position and
   `sample` as the element.
6. A loop-variable name that is already defined in the applicable scope produces
   the compiler's ordinary already-defined-variable diagnostic; there is no
   shadowing. The loop variables otherwise live in Lale's ordinary variable
   scopes, with no loop-specific lifetime.
7. An array operand selects the array roles and a lexicon operand the lexicon
   roles (`key`-role first, `value`-role second); the choice follows the
   operand's type, and a non-container operand is a compile-time error.
8. The shorthand `loop over myArr with val` binds the element only; `with`
   followed by a single position-variable spelling alone is rejected by the
   grammar (the counted form serves the position-only case).
9. Overwriting elements at existing positions during traversal (`xs[i] = v`,
   `xs[j] = v`, or a write through a reference to an element slot) compiles and
   behaves identically to the counted form: each iteration binds the element
   variable from the current `xs[i]`, a write to a later position is observed
   when the loop reaches it, and an already-bound copy is unaffected. Resizing
   or replacing the traversed array (`grow`, `shrink`, whole-array reassignment,
   replacing its containing slot) inside the traversal is a compile-time error,
   as is a call whose reachable call graph could resize or replace the
   traversed array.
10. Interpreter and AOT produce identical traversal behaviour, including on
    empty and single-element arrays.
11. Existing programs using the counted form are unaffected; no program that
    compiled before this proposal is rejected or changes meaning because of it.
12. Identifiers named `over`, `with`, `val`, `i` remain usable as ordinary
    variable names in programs that also use the construct (contextual
    recognition, consistent with LDP-0005's keyword policy).

## 8. Open Points

| #   | Open point                                                                                                                                                                                                                                                                                                                                                                                                                   | State                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| O1  | Enforcement mechanism for the resize-during-traversal prohibition (§3.2): a mutation stamp on the array descriptor (the runtime mechanism LDP-0005 §5 rejects for lexicons) versus a language-wide traversal-validity rule covering all container loops (the static-analysis direction LDP-0005 §3.5 adopts). Arrays are resized in place and their descriptors copied; the mechanism must catch a resize through any alias. | Resolved (2026-12-27): static traversal-validity analysis mirroring LDP-0005 §3.5; no runtime mutation stamp and no descriptor change. Direct resize or replacement of the traversed array (including its containing slot or a reference receiver rebind) inside its own traversal is a compile-time error; a call is rejected unless its reachable call graph provably cannot resize or replace the traversed array (global-reachability conservatism as in LDP-0005 §3.5 Q2). Element overwrites at existing positions remain allowed (§3.2). Relaxing the analysis later to accept previously rejected programs is additive and non-breaking provided the newly accepted programs have defined behaviour.                                            |
| O2  | Documentation alignment: the exact amendments to `lale.md`, LDP-0013, and `ARCHITECTURE.md` presenting the two array loop forms side by side.                                                                                                                                                                                                                                                                                | Resolved (2026-12-27): `doc/lale.md` adds the array traversal form beside the counted loop (roles, 1-based `<elements>` position, inferred element type and unit, freely chosen names, `with val` shorthand, scoping, allowed existing-position overwrite, prohibited resize/replacement). `doc/ARCHITECTURE.md` records the static traversal-validity analysis (§3.2/O1) alongside the LDP-0005 §3.5 lexicon analysis and the IR lowering equivalent to the counted form, noting that view traversal is deferred. `doc/proposals/LDP-0013-dynamic-arrays-views-and-general-references.md` cross-references LDP-0006 in the loop discussion and retains the 2.0.0 view deferral; no array or view rule changes. All three are listed in `docs-touched`. |

## Rejection rationale (2026-12-27)

LDP-0006 was rejected as a whole by the decider. Arrays continue to use the
counted loop `loop var i as u64 from 1 to xs.elements` (LDP-0013); LDP-0005's
lexicon traversal is unchanged. No specification, compiler, or test changes
were made, and no documentation outside this record was changed.

### Why the proposal was rejected

- **The counted form already covers the cases.** An empty array
  (`xs.elements == 0`) executes the body zero times, and growth inside the loop
  is well-defined because the bound is fixed at loop entry; shrinking can fail
  at the ordinary bounds check. The traversal form does not repair a correctness
  gap.
- **Direct indexed access covers element writes.**
  `samples[i] = samples[i] * 2.0` compiles and works in the current
  implementation without a reference binding. A reference is needed only when a
  no-copy reference value is actually wanted, and the counted form already
  provides it as `var s as ref of T = ref to xs[i]`.
- **The gain is ergonomic, not expressive.** The traversal form offers a shorter
  header, inferred element type and unit, the `with val` shorthand, and symmetry
  with lexicon traversal. It adds no operation that the counted form cannot
  express.
- **The array/lexicon asymmetry is justified.** A lexicon has no positional
  index and yields key/value pairs, so `loop over lex with key and val` is
  necessary. An array already exposes its position and its element through
  indexing and `.elements`, so a dedicated traversal form is optional sugar.
- **The implementation cost is disproportionate.** Even the copy-only form
  requires new grammar and AST shapes, type/unit inference, loop-variable and
  definite-initialization rules, diagnostics, documentation, tests, and
  LSP/validator coverage. The resolved O1 static traversal-validity analysis
  would add an interprocedural pass mirroring LDP-0005 §3.5 (reachable call
  graph, reference forwarding, global-reachability conservatism) for a
  convenience construct. A second canonical spelling for the same loop also
  creates a style and documentation burden.

### C1 — reference-typed loop variable (explored, not in the written proposal)

The review also considered an explicit opt-in reference binding such as
`loop over xs with i and ref val` (with shorthand `loop over xs with ref val` and
an optional `readonly ref` spelling). The element variable would be an ordinary
variable of type `ref of T`, bound per iteration to `xs[i]`; the body would use
LDP-0013 reference operations (`value at val` for scalar writes, projections for
struct/array/text/lexicon elements), with no implicit dereference and an
addressable-receiver requirement.

- It is a shorter spelling of the counted binding
  `var val as ref of T = ref to xs[i]` plus the automatic bound; it adds no
  capability.
- For a scalar element it does not give `val = val + 1`; the body is
  `value at val = (value at val) + 1`, which is more verbose than the direct
  counted `xs[i] = xs[i] + 1`. Struct and array projections work, but direct
  indexed projection (`points[i].x = ...`) also works without a reference.
- It adds grammar modifiers, an AST binding mode, inferred reference target
  types and units, addressability and rvalue checks, global-origin eligibility,
  lexicon/position rejection, root freeze for the rest of the function while
  the loop variable exists, element-level freeze for owning-buffer elements,
  definite-initialization rules, and diagnostics. A `readonly ref` variant adds
  further grammar without avoiding the freeze. This is too much surface for a
  convenience.

### C2 — write-through alias (explored, not in the written proposal)

The other considered variant would bind an element lvalue alias whose apparent
type is `T`, with `val = expr` writing `xs[i]` and `val.field = ...` writing the
current element's field.

- It contradicts Lale's ordinary variable assignment semantics: assigning a
  variable rebinds or copies its value, whereas here assignment would write to a
  different storage slot.
- It reintroduces an implicit reference binding mode and implicit dereference,
  contrary to LDP-0012 and LDP-0013 ("a reference is a type, not a mode"; no
  implicit conversions).
- For owning-buffer elements (`text`, `binary`, nested array), assigning a new
  value through the alias would replace the element, which LDP-0013's
  element-level freeze forbids while an element reference exists; it would need
  a new reference kind or fail for exactly the element types where avoiding
  copies matters most.
- Operations such as `copy of val`, `ref to val`, passing `val`, and projection
  semantics would need special rules. C2 therefore adds more complexity than C1
  with less consistent semantics.

### Outcome

C1 and C2 were rejected together with the proposal: neither is part of the Lale
1.0.0 language. The counted form is the canonical array loop. Per LDP-0001
§4.3, rejection is permanent; a future proposal for an array traversal form
must cite LDP-0006 and supply new facts, constraints, or a changed premise.
