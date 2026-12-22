---
number: LDP-0011
title: Decomposition of the `ref` Pass-Mode Decision
status: withdrawn
scope: process
milestone: 1.0.0
author: Kağan Kayal
decided-by: null
created: 2026-12-21
decided: null
implemented: null
supersedes: null
superseded-by: null
related: [LDP-0012, LDP-0013, LDP-0005]
docs-touched: []
---

# Decomposition of the `ref` Pass-Mode Decision

> **Terminology companion (non-normative):** For an illustrated explanation of the terms used in this record — binding, storage slot, origin, reference, alias, copy, and rebinding — see the [Lale Language Model](../terminology.md). It explains the vocabulary only; this record defines the rules.

## Contents

- [1. Objective](#1-objective)
- [2. Definition](#2-definition)
- [3. Rules](#3-rules)
- [4. Implementation boundary](#4-implementation-boundary)
- [5. Alternatives considered](#5-alternatives-considered)
- [6. Consequences](#6-consequences)
- [7. Acceptance criteria](#7-acceptance-criteria)
- [8. Open points](#8-open-points)
- [Annex A --- Original design discussion (non-normative)](#annex-a-----original-design-discussion-non-normative)

## 1. Objective

The `ref` keyword in Lale has three unrelated roles: the pass-mode modifier
`ref xs as T`, the reference type `ref of T` created by `ref to x`, and
the FFI return marker `ref`. The discussion started in this file
established that the pass-mode modifier is the only aliasing that is not
visible at the call site and that removing it is not a rename: it
touches reference-type coverage, alias versus handle semantics,
`copy`/`copy of` semantics, the standard library, compiler machinery, and
two existing records (`LDP-0003` and `LDP-0005`).

The discussion was never a decision record and did not comply with
LDP-0001: it had no front matter, no fixed spine, and ended with an open
question. This record was used as a temporary meta-record to take the
direction decision and decompose the work into three proper child
proposals. Once those children existed, this record was withdrawn in
accordance with LDP-0001 §4.3 (a withdrawn proposal is kept for the
record).

## 2. Definition

**Direction decision (2026-12-21): Option B — full unification.**

1. There are **no parameter pass modes**. Every parameter is passed by
   value; `copy` remains a definition-site copy-acknowledgement
   annotation, not a pass mode. `copy of T` is not a type.
2. `ref of T` is the one reference type and is **generalised to every
   value type** (numeric, `bool`, `byte`, `char`, `pointer`, `text`,
   `binary`, array, struct, enum, optional, lexicon), excluding
   `ref of ref of T` and `ref of view of T`. The caller writes `ref to x`
   to pass a reference, making aliasing explicit at the call site.
3. Through-handle access is explicit: `value at r` reads and
   `value at r = v` writes a reference's target (with `readonly ref`
   rejecting writes), distinct from `unsafe value at p` on raw pointers.

**The three child records:**

| Child | Record                                                                 | Action                                                                   | Supersession / lifecycle                                                                                                                                                                                                                        |
| ----- | ---------------------------------------------------------------------- | ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | **LDP-0012** — `Parameter Passing, ref Values, and Alias Explicitness` | New draft created 2026-12-21                                             | `supersedes: null` (no existing LDP owned the core-language parameter-passing rules). Updates `doc/lale.md` and `doc/ARCHITECTURE.md`; `doc/TODO.md` and `doc/roadmap.md` are checked and updated where they describe pass modes or references. |
| 2     | **LDP-0013** — `Dynamic Arrays, Views, and General References`         | New draft created 2026-12-21 as the **complete restatement** of LDP-0003 | `supersedes: LDP-0003`. LDP-0003 remains accepted and frozen until LDP-0013 is accepted; on acceptance LDP-0003 becomes `superseded` and `superseded-by: LDP-0013`.                                                                             |
| 3     | **LDP-0005** — `Built-in lexicon Container Type`                       | **Revised in place** to revision 33 (draft)                              | No new successor record. LDP-0005 was still a draft, so LDP-0001 permits in-place revision. Its `ref` parameter rules become `ref of lexicon` reference-value rules.                                                                            |

The full amended reference decision (including representation, freeze,
escape, FFI, and acceptance criteria) lives in LDP-0013 because LDP-0003
is accepted and LDP-0001 requires a superseding record to restate the
complete decision rather than a delta. The core-language parameter rule
lives in LDP-0012. LDP-0005 revision 33 carries the lexicon-specific
rules and adopts both.

## 3. Rules

1. LDP-0012, LDP-0013, and LDP-0005 revision 33 are independent draft
   proposals; each owns its own acceptance, implementation, and open
   points. This record decides only the direction and the decomposition.
2. LDP-0013 is the complete restatement of LDP-0003 under Option B. Its
   body must be readable without LDP-0003; section references that LDP-0003
   also used retain their meaning where the rule is unchanged.
3. LDP-0003 is not edited by this record. Its front matter changes to
   `superseded` / `superseded-by: LDP-0013` only when LDP-0013 is
   accepted (LDP-0001 §4.1, §4.3).
4. LDP-0005 is revised in place, as a draft, to revision 33; it cites
   LDP-0012 and LDP-0013 and updates its `ref`-parameter rules, criteria,
   and implementation boundary.
5. `doc/lale.md` and `doc/ARCHITECTURE.md` are the governing documents
   for the core-language rules that have no prior LDP (parameter passing,
   raw pointers, memory safety). Their affected sections are listed in
   LDP-0012 and LDP-0013 `docs-touched`.
6. `doc/TODO.md` and `doc/roadmap.md` are checked for entries that
   describe pass modes or reference limits. The affected entries are
   recorded in LDP-0012 and LDP-0013 `docs-touched` and implementation
   boundaries.
7. Once the three children exist, this record is withdrawn with a dated
   Status note; it remains in the flat `doc/proposals/` directory with its
   permanent number.

## 4. Implementation boundary

This record changes only `doc/proposals/LDP-0011-ref-pass-mode-vs-reference-types.md`.
It creates or revises the three child records (`LDP-0012-…`,
`LDP-0013-…`, and `LDP-0005-…`); implementation of the language change is
bounded by those records. No source, test, standard-library, roadmap, or
TODO implementation change is part of this meta-record.

## 5. Alternatives considered

| Alternative                                                          | Outcome                                                                                                                                                                                                                                                                     |
| -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Keep LDP-0011 as the single proposal containing the whole design** | Rejected. It would mix core parameter passing, a full restatement of LDP-0003, and lexicon rules in one record whose supersession target is a single existing proposal; the reviewer could not accept the core rule without accepting the entire lexicon/array restatement. |
| **Write one proposal that supersedes both LDP-0003 and LDP-0005**    | Rejected. LDP-0003 is accepted/frozen while LDP-0005 is a draft; LDP-0001 has no multi-supersession relation, and the lexicon record can be revised in place while still a draft.                                                                                           |
| **Leave LDP-0011 as an informal discussion file**                    | Rejected. `doc/proposals/` is the proposal corpus; a file there must use the LDP-0001 front matter and spine. Withdrawal keeps the history while making the record compliant.                                                                                               |
| **Delete LDP-0011 after creating the children**                      | Permitted for a draft (number retired), but rejected here so the decomposition rationale and the original discussion remain citable.                                                                                                                                        |
| **Full Option B split into three child records** (adopted)           | Each decision has one owner and one supersession target; LDP-0003 is restated completely in one successor; LDP-0005 stays a single draft revised in place.                                                                                                                  |

## 6. Consequences

**What becomes easier.** Each child record has a clear scope and an
explicit supersession or revision path. The core rule (LDP-0012) can be
reviewed independently of the large reference restatement (LDP-0013) and
the lexicon draft (LDP-0005). The original discussion remains available in
Annex A.

**What becomes harder.** LDP-0013 is deliberately a very large complete
restatement of LDP-0003; LDP-0001 forbids a partial amendment. The three
records must stay consistent on cross-cutting terms (`ref of T`, `ref to
x`, `value at`, `copy`, `readonly ref`, and the two reference
representations).

**What becomes impossible or postponed.** LDP-0011 is not a decision
record for the language; no implementation may cite it as the governing
rule once withdrawn. A future change to the core rule needs a new
proposal or an accepted child record, not a resurrection of LDP-0011
(LDP-0001 §4.3: a withdrawn proposal is not reopened; a renewed effort is
a new proposal referencing it).

## 7. Acceptance criteria

| Requirement                                                                                                                                                                               | Verification               |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------- |
| This record has the LDP-0001 front matter and the H1 matches `title`                                                                                                                      | file inspection            |
| The three children exist: LDP-0012, LDP-0013 (complete restatement of LDP-0003, `supersedes: LDP-0003`), and LDP-0005 revision 33                                                         | file inspection            |
| LDP-0003 remains unchanged (accepted/frozen) until LDP-0013 is accepted                                                                                                                   | file inspection / Git diff |
| LDP-0005 is revised in place to revision 33 with a revision-history entry                                                                                                                 | file inspection            |
| This record has status `withdrawn` and a dated Status note recording the reason                                                                                                           | file inspection            |
| `doc/lale.md` and `doc/ARCHITECTURE.md` are named in the child `docs-touched`; `doc/TODO.md` and `doc/roadmap.md` are checked and their affected entries recorded in the child boundaries | document review            |

## 8. Open points

| #   | Open point                                                                                                                  | State                                                                                                                   |
| --- | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| O1  | Acceptance and implementation of the core rule, the LDP-0003 restatement, and the lexicon revision                          | Out of scope — each child record owns its own status, acceptance, and implementation.                                   |
| O2  | A new design for the areas this discussion deferred (for example resizing through a reference or views of reference values) | Out of scope — recorded in LDP-0013 §8.1.1 as deferred/open for the view layer; a future proposal is required.          |
| O3  | Reopening this meta-record                                                                                                  | Resolved — withdrawn records are not reopened; a renewed effort is a new proposal referencing LDP-0011 (LDP-0001 §4.3). |

## Status notes

- 2026-12-21 — Withdrawn after its purpose was fulfilled: the direction
  decision (Option B) and decomposition were adopted by the three child
  records created the same day — LDP-0012, LDP-0013 (complete restatement
  of LDP-0003), and LDP-0005 revision 33 (revised in place).

## Annex A --- Original design discussion (non-normative)

The original discussion is preserved here for history; it is not a
normative rule and is superseded by the child records.

> Hmm, the pass mode ref doesn't seem to fit very well that everyting is explicit in Lale and there are no aliases. Now, let's think about the following idea without changing anything:
>
> What if we remove pass mode entirely? The user is left with a choice to pass an array/text/binary as a reference and the default copy. The default copy gives a warning. To supress that warning, we could introduce `copy of T` as a counterpart of `ref of T`. On the caller side, the user would either write a variable name and that would be copied or the user would use `ref to` to make the reference explicit.
>
> With the pass mode `ref`, there is no need to alter the caller side and that is implicit behaviour, which confused me.

The discussion's three roles of `ref`:

| Role                      | Example                                             | Meaning                                                          |
| ------------------------- | --------------------------------------------------- | ---------------------------------------------------------------- |
| Pass-mode modifier        | `fn f(ref xs as array of i32)`                      | alias of the caller's variable; no call-site marker              |
| Reference type            | `xs as ref of array of i32`, `readonly ref of text` | handle value over a count-carrying source; created by `ref to x` |
| Creation / copy operators | `ref to xs`, `copy of x`                            | reference creation and owned-copy expressions                    |

The four findings that shaped the split:

1. **Coverage.** `ref of T` originally covered only count-carrying types
   (array, `text`, `binary`). Pass-mode `ref` was the only in-place
   mutation for scalars, structs, optionals, and lexicons. Removing pass
   mode therefore required generalising `ref of T` to all types, adding
   through-handle access, or retaining a residual modifier.
2. **Alias versus handle.** Pass-mode `ref` was an alias (no rebinding,
   accepted string literals); `ref of T` is a handle value (local
   rebinding, `ref to` originally rejected literals). The lexicon's
   internal-temporary-reference reasoning (O12) was affected.
3. **`copy of T` is not a type.** The aggregate-copy warning fires at the
   definition site; caller-side `copy of x` cannot silence it, and `copy`
   already exists as the definition-site annotation.
4. **Migration footprint.** ~80 parameter declarations, stdlib
   signatures, tests/examples, and compiler machinery keyed on
   `ParameterPassMode::ByRef` were affected.

The options considered were **A** (call-site marker for pass-mode `ref`),
**B** (full unification: remove pass mode, generalise `ref of T` to all
types, caller writes `ref to x`), **C** (rename the pass-mode keyword),
and **D** (hybrid). Option B was chosen and is recorded in §2.
