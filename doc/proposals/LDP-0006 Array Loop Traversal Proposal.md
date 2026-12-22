---
number: LDP-0006
title: Array Traversal Form of the Loop Construct
status: draft
scope: language
milestone: 1.0.0
author: Kağan Kayal
decided-by:
created: 2026-12-06
decided:
implemented:
supersedes:
superseded-by:
docs-touched:
  - doc/lale.md
  - doc/proposals/LDP-0003-dynamic-arrays-and-views.md
---

# Array Traversal Form of the Loop Construct

> **Terminology:** Terms in this record follow the [Lale Terminology](../terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the terms used here — variable, binding, storage slot, origin, descriptor, reference, copy, and move — read it. The terminology guide is non-normative for language rules; this record defines the rules.

## 1. Objective

Lale's loop construct today has a counted form for traversing arrays, specified
by LDP-0003 as the standard idiom:

```
loop var i as u64 from 1 to xs.elements
{
    ...
}
```

This form is explicit and efficient, but it forces the programmer to manage a
counter, remember the base (1-based), and index into the array (`xs[i]`) to reach
the element. LDP-0005 introduced a traversal form for lexicons —
`loop over lex with key and val` — which names the traversal directly, infers
the bound roles, and needs no counter management. The objective of this proposal
is to give **one-dimensional arrays** the same direct traversal form, completing
the symmetric pair:

```
loop over myArr with i and val
```

so that the two container kinds of the core language share one loop mental model
(position/element and key/value role pairs), a reader can traverse either
container without reading its internals, and the common bug sources of counted
loops (off-by-one, wrong bound, forgotten `end loop`) disappear for the
read-only traversal case.

This proposal is a **follow-up extracted from LDP-0005**, where the array form
was deliberately excluded from that record's scope (LDP-0005 §8, O3). It decides
the questions LDP-0005 deferred: the array form's basis, the counter's unit,
and its documentation alignment with LDP-0003.

## 2. Definition

The loop construct gains an array traversal form:

```
loop over myArr with i and val
{
    ...
}
```

- `over` is the preposition of the traversal form, shared with the lexicon loop
  (LDP-0005 §2.3).
- `with` introduces exactly two loop variables: **position first, element second**,
  mirroring key-before-value in the lexicon form.
- **Roles:** the first loop variable is the position of the element within the
  array; the second is the element itself.
- **Basis:** the position is **1-based**, matching the counted idiom of
  LDP-0003 (`from 1 to xs.elements`). One convention across all array
  positioning.
- **Types are inferred from the array's type:** for `array of i32`, the element
  variable is `i32`; for `array of f64 in <K>`, it is `f64 in <K>` (the ordinary
  unit-inference rule, `lale.md` § Unit Inference).
- **Unit of the position variable:** it carries the `<elements>` unit, exactly
  as the counted form's counter does per LDP-0003 (a binding without a declared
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

```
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

```
loop over xs with i and val { ... }        # traversal form
loop var i as u64 from 1 to xs.elements
{
    var val as i32 = xs[i]                  # counted form, manually bound
    ...
}
```

Both visit the same elements in the same order; the traversal form simply
performs the binding and the bounds-checking for the programmer.

### 3.2 Mutation during traversal

- **Writing to the current element through the element variable is not part of
  this proposal.** The element variable is bound as a per-iteration copy in the
  read-only traversal form; the body that needs to write the array uses the
  counted form with `xs[i] = …`.
- Resizing the array (`push`, `pop`, capacity growth, or any operation changing
  `.elements`) during traversal is prohibited. The mechanism follows the
  language-wide rules for invalid traversal state: LDP-0005 §3.5 adopts static
  traversal-validity analysis for lexicons and LDP-0005 §5 records the rejected
  runtime generation-stamp alternative; the precise enforcement for arrays (a
  mutation stamp on the descriptor vs. a language-wide traversal rule) is
  recorded as open point O1.
- Overwriting elements at existing positions during traversal is not addressed
  by this proposal (the element-variable copy is unaffected regardless); whether
  a defined in-place overwrite semantic is added later is deferred with the view
  and slice machinery.

### 3.3 Ownership and views

- For an owned array, the traversal form takes no new reference: the loop reads
  elements under the array's existing access rules.
- For a `view of array of T`, the traversal form iterates the view's extent:
  the position variable ranges over 1 through the view's `.elements`, and the
  element variable yields the viewed elements. No new ownership semantics are
  introduced.
- Readonly views iterate normally; writes through the element variable are
  already excluded by §3.2.

## 4. Implementation Boundary

- Touched: the loop construct (accepting an array operand, inferring the two
  loop-variable types and their units from the array's type); the type checker
  (loop-variable inference including `<elements>` and value units, and
  already-defined-variable diagnostics for loop-variable names); the interpreter
  and AOT code generator (lowering to the equivalent of the counted form, or to
  a direct traversal when profitable — observable behaviour must be identical).
- Not touched: the counted loop form (unchanged, still canonical for custom
  bounds and mutation); array types, descriptors, and their ownership model
  (LDP-0003's territory); the lexicon loop (LDP-0005 §2.3 — this proposal only
  mirrors its naming); views' internal machinery; the variable scoping rules
  (loop variables use them unchanged; no new scope is introduced).
- The lowering is permitted to reuse the counted form's bounds logic, so no
  second bounds-checking implementation is required.

## 5. Alternatives Considered

| Alternative                                                                    | Outcome                                                                                                                                                                                                                                                                                                            |
| ------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Keep the counted form only; no array traversal syntax                          | Rejected. It leaves lexicons and arrays with asymmetric loop forms, and keeps off-by-one and bound-management bugs in the most common read-only case. The two-container symmetry (`key`/`val` and `i`/`val` role pairs) is a teaching asset LDP-0005 deliberately anticipated.                                     |
| Replace the counted form with the traversal form                               | Rejected. The counted form is needed for custom bounds, steps, write-back mutation, and position arithmetic; LDP-0003's idiom is established in existing code and documentation. Addition, not replacement (§3.1).                                                                                                 |
| 0-based position                                                               | Rejected. LDP-0003's counted idiom is 1-based (`from 1 to xs.elements`); introducing a 0-based parallel position would create exactly the off-by-one confusion between the two forms that this proposal exists to remove. One convention everywhere.                                                               |
| Position variable without the `<elements>` unit (plain `u64`)                  | Rejected. The counted form's counter carries `<elements>` by unit inference; the traversal form's position variable must be interchangeable with it and with `.elements`, or unit-checked code mixing the two forms would fail.                                                                                    |
| Other binders: `each val`, bare `val`, `for`-style `in`                        | Rejected in favour of uniform `with`. One binder word across arrays and lexicons teaches once; `each` and `in` would add keywords and fragment the loop grammar.                                                                                                                                                   |
| `with val` as the only array form (no position)                                | Rejected as primary, retained as shorthand. The full form mirrors the lexicon skeleton and names both roles; the element-only case is common enough to warrant the contraction.                                                                                                                                    |
| Fixed loop-variable names (`i`, `val`) as grammar words                        | Rejected, consistent with LDP-0005: the names after `with` are freely chosen identifiers; fixing them would waste two words of the identifier space as pseudo-keywords. Only the _order_ of the roles (position first, element second) is fixed.                                                                   |
| A loop-specific scope (loop-local variables, shadowing) for the loop variables | Rejected, consistent with LDP-0005 §2.3: loop variables are ordinary variables under Lale's two variable scopes; a name already defined in the applicable scope produces the ordinary already-defined-variable diagnostic. A third, loop-local scoping rule would be exactly the kind of special case Lale avoids. |
| Iterator objects or an `entries()` API                                         | Rejected, for the same reasons recorded in LDP-0005: exposes machinery, needs protocols, buys nothing for a language whose arrays are already indexable.                                                                                                                                                           |

## 6. Consequences

- What becomes easier: read-only traversal of arrays without counter management;
  one loop mental model across both core containers; fewer off-by-one
  opportunities in the most common array operation; tutorial code that reads
  like English ("loop over the samples with position and value"); loop variables
  named to fit the program's domain vocabulary.
- What becomes harder: the loop construct now has two traversal forms and a
  counted form; the grammar must keep them unambiguous (an array operand
  selects the array roles, a lexicon operand the lexicon roles — the operand's
  type decides, as with dot access in LDP-0005 §2.2).
- What becomes impossible (or postponed): writing through the element variable
  (stays with the counted form), position-only binding without an element
  (stays with the counted form), custom bounds or stepping in the traversal
  form (stays with the counted form). Multidimensional and jagged arrays are
  explicitly out of scope (they belong to LDP-0003's domain and have their own
  established loop-per-dimension idiom).
- Documentation consequence: LDP-0003, `lale.md`, and `ARCHITECTURE.md` must
  present the two array loop forms side by side — traversal form as the
  read-only default, counted form as the general instrument — so a single
  canonical story exists (the reason this proposal lists all three in
  `docs-touched`).

## 6a. Brief Note on Scope Discipline

This proposal specifies only the array traversal form. It does not modify the
lexicon loop, does not introduce iterators or pair types, and does not change
array types or views. It exists because LDP-0005 §8 O3 demanded a disposition,
and the honest disposition was "wanted, but belonging to its own record".

## 7. Acceptance Criteria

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
9. A traversal over a view iterates the view's extent and yields the viewed
   elements; a traversal over a readonly view behaves identically apart from
   write exclusion (writes are already not part of this form).
10. Interpreter and AOT produce identical traversal behaviour, including on
    empty and single-element arrays.
11. Existing programs using the counted form are unaffected; no program that
    compiled before this proposal is rejected or changes meaning because of it.
12. Identifiers named `over`, `with`, `val`, `i` remain usable as ordinary
    variable names in programs that also use the construct (contextual
    recognition, consistent with LDP-0005's keyword policy).

## 8. Open Points

| #   | Open point                                                                                                                                                                                                                                                                                                                                                                                                                   | State                                                                                                                                                                                                                                                                    |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| O1  | Enforcement mechanism for the resize-during-traversal prohibition (§3.2): a mutation stamp on the array descriptor (the runtime mechanism LDP-0005 §5 rejects for lexicons) versus a language-wide traversal-validity rule covering all container loops (the static-analysis direction LDP-0005 §3.5 adopts). Arrays are resized in place and their descriptors copied; the mechanism must catch a resize through any alias. | Deferred — requires the aliasing/ownership analysis that belongs to the view machinery's follow-up in LDP-0003; must receive a disposition (numbered follow-up or explicit out-of-scope statement with the interim behaviour documented) before this record is accepted. |
| O2  | Documentation alignment: the exact amendments to `lale.md`, LDP-0003, and `ARCHITECTURE.md` presenting the two array loop forms side by side.                                                                                                                                                                                                                                                                                | Open — resolve with the concrete edit list before acceptance; the affected documents are already in `docs-touched`.                                                                                                                                                      |
