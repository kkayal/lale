---
number: LDP-0010
title: The Lale Design Database System
status: draft
revision: 10
scope: process
milestone: 1.0.0
author: Kağan Kayal
decided-by: null
created: 2026-12-12
decided: null
implemented: null
supersedes: LDP-0001
superseded-by: null
docs-touched:
  - AGENTS.md
  - CONTRIBUTING.md
  - README.md
  - doc/ARCHITECTURE.md
  - doc/ABI_SPECIFICATION.md
  - doc/IR_SPECIFICATION.md
  - doc/lale.md
  - doc/stdlib.md
  - doc/terminology.md
  - doc/roadmap.md
  - doc/TODO.md
  - doc/advanced.md
  - doc/silent_errors_audit.md
  - doc/Lale Programmer Silent Errors.md
  - doc/security/README.md
implementation-touched: [db/schema.sql, db/export/, scripts/]
---

# The Lale Design Database System

> **Self-application note.** This record is drafted under the process it is intended to replace, so it carries LDP-0001-style front matter and a number. On acceptance, the numbering regime it institutes replaces the one that names it: this file is transcribed into the database like every other migrated record, keeps its historical name permanently, and its own governance metadata is henceforth a historical artifact. See Open points, O4.

## 1. Objective

The objective is unchanged from LDP-0001: give every significant Lale design decision a permanent, citable record that answers three questions:

- **What is the rule?**
- **Why is the rule that way?**
- **What did we reject, and why?**

LDP-0001 achieved this with a corpus of numbered Markdown files. Practice exposed structural deficiencies of the flat-file model, not mere inconvenience:

- **Loose coupling.** Design principles and decisions lived simultaneously in the proposal corpus, `ARCHITECTURE.md`, and `AGENTS.md`, under two governance regimes with opposite mutability rules. Copies drifted invisibly; no tool can check semantic agreement between prose paraphrases.
- **Whole-proposal status.** A complex proposal was one indivisible unit: it could not be partly implemented while other parts remained in discussion, and LDP-0001 §3.2 needed a special clause to paper over this.
- **Single category per proposal.** A proposal touching language and stdlib alike was forced to pick one `scope:` value, distorting the record of what it actually changed.
- **Untraceable coverage.** Nothing linked decisions to implementation details to test criteria; "is every accepted decision verified?" was unanswerable.
- **Rejected material in the dark.** Rejected proposals and losing alternatives existed as files nobody browses, instead of queryable rows.
- **Open points outside the record.** Unresolved questions lived in prose §8 tables with no identity, no disposition tracking, and no link to the decisions they concerned; the rule that acceptance requires resolved open points was unenforceable prose.
- **Prose tables drifting from their own records.** A proposal file's hand-maintained status lines, alternatives tables, and open-point tables could silently contradict its own front matter and the corpus.

This proposal replaces the file corpus with a **relational design database** as the single source of truth — for tabular facts _and_ document prose — applying established requirements-management discipline — traceability (every rule can be followed to the checks that verify it), coverage (no accepted rule lacks a verification), referential integrity (a reference from one record to another cannot dangle), and derived documents (documents generated from the record rather than maintained beside it) — to language design. Git remains the archive; every document becomes a generated export.

## 2. Definition

### 2.1 The single source of truth

The canonical record — the single authoritative version of the design history — is a **SQLite database**: a small, self-contained database engine that keeps a whole database in one file and needs no server process. Its committed form is **deterministic SQL text files**: plain-text scripts that, run in a fixed order, reproduce the same database exactly, character for character. The database stores _everything_: structure in tables, prose in document templates — a template being a row that holds a document's fixed text with marked gaps where the renderer inserts rows. The rendered documents are exports. Each fact has exactly one home, determined by its nature — tabular facts in their tables, document prose in template rows.

A fresh database clone reconstructs the complete record with one unambiguous import procedure: `db/schema.sql` (pure **DDL** — data-definition language, the SQL statements that create tables and indexes — plus views and triggers; no data) first; then the data exports in the dependency order specified in Appendix C. The **seed** — the initial reference rows (`people`, `categories`, `status_transitions`; specified in Appendix A) that must exist before anything references them — is imported before decisions. Principle rows are initially imported with `replaced_by=NULL`; after all principle rows exist, `principle_replacements.sql` restores the self-referencing links. Every decision row is exported initially as `draft`; after all rows and relationships have been imported, `decision_statuses.sql` replays a deterministic, permitted transition path to each decision's current status. This preserves the rule that new rows enter as drafts while still allowing a fresh clone to reconstruct a populated database. The **idempotence** check — re-running the exporter and confirming the output is unchanged — covers all data, seeds, and the status-replay script. No sanctioned import or maintenance path uses `INSERT OR REPLACE`. Database-resident `BEFORE INSERT` guards reject insertion over an existing identity (including conflicts on alternate unique keys) for protected record tables; mutable records are changed with explicit `UPDATE` statements. The guards, rather than `recursive_triggers`, are the primary protection against REPLACE's implicit delete.

### 2.2 Repository layout

```text
db/
  schema.sql               # pure DDL: tables, views, triggers (no data)
  export/                  # committed deterministic SQL text files (the database,
                           #   including category/people/status seeds and status replay)
scripts/
  sqlite3.sh               # sqlite3 wrapper: enables PRAGMA foreign_keys and
                           #   recursive_triggers on every connection
  export_design_db.sql     # emits db/export/ — the ONLY sanctioned SQL exporter
  validation_queries.sql    # V1–V18; run by CI and readable by humans
  tests/                    # executable SQLite schema, import, and renderer fixtures
  render_documents.sh      # renders documents from templates + rows; closed
                           #   placeholder registry; unknown placeholder = failure
  freeze_audit.sh          # Git-history check: frozen rows unchanged since baseline
  validate_design_db.sh    # CI: import, V1–V18, idempotence, exporter shape check,
                           #   placeholder registry, rendering, freeze audit
doc/
  proposals/               # rendered proposal documents (key-based filenames) and
                           #   untouched legacy LDP-NNNN files (historical artifacts)
  ARCHITECTURE.md          # rendered export
  ABI_SPECIFICATION.md     # rendered export
  IR_SPECIFICATION.md      # rendered export
  lale.md                  # rendered export from its initial documents row; authored
                           #   template prose plus generated decision-register appendix
  stdlib.md                # rendered export
  terminology.md           # rendered export
  roadmap.md               # rendered export
  TODO.md                  # rendered export
  advanced.md              # rendered export
  silent_errors_audit.md   # rendered export
  Lale Programmer Silent Errors.md # rendered export
  security/README.md       # rendered export
AGENTS.md                  # rendered export
CONTRIBUTING.md            # rendered export; references the database process
README.md                  # rendered export
```

### 2.3 Tables

Each row is identified by a **primary key**, a value that uniquely names the row within its table; a **foreign key (FK)** is a column whose value must match a primary key in another table, so the database itself refuses to create a reference to a row that does not exist. The tables are:

| Table                           | Purpose                                                                    | Primary key                 | Key references (FK)                                 |
| ------------------------------- | -------------------------------------------------------------------------- | --------------------------- | --------------------------------------------------- |
| `people`                        | authors and deciders                                                       | `handle`                    | —                                                   |
| `categories`                    | design-space areas (language, stdlib, …)                                   | `key`                       | — (seeded data lives in `db/export/`)               |
| `documents`                     | exported documents: template prose + placeholders                          | `key`                       | — (`path` UNIQUE — render destination)              |
| `proposals`                     | grouping; renders to exactly one document; carries informational milestone | `key`                       | `author → people`, `document → documents` (UNIQUE)  |
| `proposal_docs`                 | documentation a proposal obliges to update                                 | (`proposal`,`doc_path`)     | `proposal → proposals`                              |
| `proposal_implementation_paths` | implementation/configuration paths a proposal changes                      | (`proposal`,`path`)         | `proposal → proposals`                              |
| `principles`                    | standing design guidance; `replaced_by` names a successor principle        | `key`                       | `category → categories`, `replaced_by → principles` |
| `decisions`                     | one row per design decision, own status, category, and rationale           | `key`                       | `category`, `proposal`, `owner`, `decided_by`       |
| `alternatives`                  | rejected and also-considered options, mandatory rationale                  | `key`                       | `decision → decisions`                              |
| `open_points`                   | unresolved questions with a disposition vocabulary                         | `key`                       | `raised_by → people`, `deferred_to → decisions`     |
| `open_points_decisions`         | m:n open points ↔ decisions                                                | (`decision`,`open_point`)   | → `decisions`, `open_points`                        |
| `implementation_details`        | reusable realization details; not frozen                                   | `key`                       | —                                                   |
| `test_criteria`                 | reusable testable verification statements                                  | `key`                       | —                                                   |
| `decision_details`              | m:n decisions ↔ implementation details                                     | (`decision`,`detail`)       | → `decisions`, `implementation_details`             |
| `detail_tests`                  | m:n implementation details ↔ test criteria                                 | (`detail`,`test`)           | → `implementation_details`, `test_criteria`         |
| `supersessions`                 | the replacement chain (strict: one successor per predecessor)              | (`predecessor`,`successor`) | → `decisions` (twice)                               |
| `status_transitions`            | permitted decision-status transitions (reference data)                     | (`from_status`,`to_status`) | —                                                   |

Notes: `proposal_docs.doc_path` deliberately has no FK — an obliged document may live outside the rendered set (external specs, issue templates); the list is an obligation registry, not a containment relation. `principle_decisions` is deliberately deferred: this revision does not create an unpopulated provenance relation. A future proposal may add it only when it defines migration mappings and validation that populate it at introduction. The complete normative DDL is **Appendix A**; the entity-relationship overview is **Appendix E**.

### 2.4 Derived facts are never stored

A **view** is a saved query: it stores no data of its own and is recomputed each time it is read, which is why facts derived from rows never need to be stored. The views are:

| View                 | Derives                                                                                                                              |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------ |
| `proposals_numbered` | proposal numbers, generated at export by a deterministic order (§3, R3)                                                              |
| `proposal_progress`  | whole-proposal status with honest outcomes (`in-review`, `partial`, `superseded`, …); includes the count of open points per proposal |
| `current_decisions`  | the clean set of governing decisions, without the ballast of the past                                                                |

The whole-proposal status flaw is eliminated by construction: a proposal is exactly as far along as its slowest decision.

### 2.5 Documents are templates rendered from the database

Every exported document is a **template**: a `documents` row containing authored markdown — the document's framing prose, headings, and structure — plus **placeholders** marking where database renderings are inserted. A placeholder is a name in double braces, such as `{{decisions}}`, that the renderer replaces with rows from the database. Tabular facts live in their tables and are rendered into placeholders; they are never hand-retyped inside a template.

A proposal-kind template contains **only framing**: structure, introduction, background, and motivation. Decisions, their rationale, alternatives, implementation details, and test criteria render exclusively from rows via registry placeholders such as `{{decisions}}`, `{{rationales}}`, `{{alternatives}}`, `{{details}}`, and `{{tests}}`. Implementation details and test criteria are reusable traceability records, not owned by one proposal: their proposal context is derived through their linked decisions. A proposal template restating record content in prose is a document-review failure.

The export script owns a **closed registry** of named renderings — a fixed, versioned list of permitted placeholder names, each backed by a view or fixed query listed in the registry in Appendix C — for example `{{register:abi}}` (governing decisions of a category), `{{progress}}` (proposal progress table), `{{open-points}}` (open-point dispositions), `{{table:abi-layout}}` (a curated row rendering such as the ABI type-layout table). A template containing an unknown or malformed placeholder is a **build failure**; templates never contain free SQL.

**Placeholder syntax and escaping.** The renderer substitutes only _outside fenced code blocks_ — blocks delimited by triple backticks — so that everything inside a ``` fence passes through untouched and code samples may freely contain `{{` (C initializer lists, format strings). In prose, `\{{` renders as a literal `{{`. Outside fences, any other `{{…}}` that does not match a registry name is a build failure.

**Stable rationale anchors.** A rationale reference has the exact form `documents:<document-key>#<anchor-id>`. The anchor ID is a non-empty lowercase slug matching `[a-z0-9][a-z0-9-]*`. A template declares an anchor with the exact marker `<!-- lale-anchor: <anchor-id> -->` outside fenced code blocks. The renderer scans the source template (not the rendered output), requires exactly one matching marker in the referenced document, and fails on zero or duplicate matches. The marker is retained in the rendered document so the reference remains directly inspectable. V10 validates the reference's structure and document identity; renderer validation establishes anchor existence. A heading slug alone is not an anchor because heading-slug algorithms vary across renderers.

Every rendered document begins with a **provenance stamp**: a one-line comment recording that the file was generated rather than written by hand:

```text
<!-- Generated from db/export — do not edit. Changes belong in the database. -->
```

Because every table inside a rendered document is a projection of validated rows, a document can no longer contradict the record: the hand-maintained prose table that drifted from its own metadata is structurally impossible.

### 2.6 When a record is required

Unchanged in substance from LDP-0001 §2, now expressed through `categories` rows. A decision row is required for a change to language syntax, semantics, or the type system; the IR contract or a compiler invariant; the ABI or extern-boundary behaviour; the public standard-library API; a documented diagnostic contract; or this process. Not required: bug fixes restoring documented behaviour, no-effect refactors, tests of existing behaviour, in-design performance work. When unclear, record the decision — a short row is cheaper than a lost argument.

## 3. Rules

- **R1 — Canonicality.** The database content is the single source of truth, for structure and prose alike. Every other rendering of it is an export with a provenance stamp. Any fact appearing in two places is by definition an export.

- **R2 — Natural keys.** Entity tables are keyed by an immutable, non-empty lowercase slug matching `[a-z0-9-]`; relationship tables use composite natural keys formed from their parents' keys. A **natural key** is chosen from the data itself — here, a readable slug such as `lexicon-key-order` — rather than a **surrogate key**, an arbitrary number the database assigns. Natural keys are used throughout because they stay meaningful in citations, diffs, and conversation. No auto-increment integers. A key is assigned at creation and never renamed (enforced by a **trigger**, a small SQL program that runs automatically on insert, update, or delete and can abort the operation; Appendix A); supersede instead. Rows that are cited may not be deleted — deprecate with a successor. **Referential integrity is restrictive**: no foreign key cascades; deleting a cited row is refused by the database. A young draft may be deleted by removing its children first, by hand, in a reviewable commit. Settled decisions, their alternatives, all principles, and settled proposal documents/proposals are protected by `BEFORE DELETE` triggers. Protected identity tables also have `BEFORE INSERT` guards that reject a conflict with any PRIMARY KEY or alternate UNIQUE key before SQLite can perform REPLACE's implicit delete. These guards intentionally reject `INSERT OR REPLACE` and `INSERT ... ON CONFLICT DO UPDATE` — two SQLite shorthands that, on a collision with an existing row, silently delete the old row and insert the new one — on those guarded tables; use explicit `UPDATE`. The triggers protect against accidental misuse, not deliberate **schema surgery** such as `DROP TRIGGER` (removing a guard by hand); Git history and the freeze audit remain authoritative for that threat. No sanctioned workflow uses REPLACE. Mutable traceability and open-point rows may use ordinary update/upsert behavior only where their own constraints permit it.

- **R3 — Numbers are renderings.** Proposal numbers are never stored. They are generated at export time by `proposals_numbered`, ordered by (`created`, `key`); the numbering preference (by date, alphabetically, by category) is changed in that one view. Numbers are **display ordinals, not identifiers**: inserting an earlier-dated proposal shifts every later ordinal, and nothing prevents that, because numbers are never a citation target. The natural key is the only stable identifier; cite keys. `proposals.created` is mechanically immutable (Appendix A, trigger).

- **R4 — Decision status.** Each decision has exactly one status: `draft`, `submitted`, `accepted`, `rejected`, `withdrawn`, `implemented`, `superseded`. New decisions enter as `draft`; `submitted` cannot be skipped. Permitted transitions are data in `status_transitions` and are enforced by a trigger (Appendix A). `rejected`, `withdrawn`, and `superseded` are terminal; reopening requires a new decision citing the old one. The permitted transitions are: `draft → submitted`, `draft → withdrawn`, `submitted → accepted`, `submitted → rejected`, `submitted → withdrawn`, `accepted → implemented`, `accepted → superseded`, and `implemented → superseded`. The schema permits only these eight pairs; it rejects additional pairs and prevents existing pairs from being edited or deleted. V15 verifies that the complete seed is present. A transition commit in Git is the authoritative event record. The committer is the recorded repository actor; the Git commit date is authoritative for transitions that have no dedicated row date. `decided` and `decided_by` record the settlement date and named decider for acceptance, rejection, or withdrawal — the **adjudication metadata** — and a superseded decision retains the values from its accepted state. `implemented` records the implementation date; `supersessions.created` records the supersession date. A Git committer is not necessarily the substantive decision-maker, so the named `decided_by` field remains authoritative for adjudication. Acceptance means settled; implementation means delivered, with documentation updated and all linked criteria verified. Verification execution results live in CI history, outside the database; `implemented` is the **attestation** — the recorded claim, linked to CI history — that the accepted decision has been delivered and that its verification evidence is available in CI history.

- **R5 — Freeze.** A decision is **settled** when it first enters any of these statuses: `accepted`, `implemented`, `superseded`, `rejected`, or `withdrawn`. Only `draft` and `submitted` are unsettled. Settled decision content is immutable: summary, rationale, rationale reference, category, origin, and other substantive decision fields cannot be revised. After settlement, the only permitted decision-row changes are the R4 status transition itself and setting `implemented` once on the permitted `accepted → implemented` transition. `decided`, `decided_by`, and all other columns are immutable once set. The first transition into any settled status establishes the decision's **freeze baseline** — the commit against which every later version is compared — and later transitions never reset it.

  Alternatives freeze with their owning decision at that same first settled transition. Every alternative must exist before the owner settles. Appendix A rejects insertion, update, or deletion after settlement; the first settled commit is therefore also the alternatives' freeze baseline. This includes rejected and withdrawn decisions, whose reasoning remains part of the historical record. A successor restates the complete current rule, so a reader never replays the chain. There is deliberately **no amendment relation and no partial form**. The predecessor flips to `superseded` only after its successor is accepted. The permitted `accepted → implemented` transition and its implementation date do not reset the baseline.

  Freeze also applies to principles from their first insertion and to proposal templates when their computed status first becomes a settled, non-editable outcome (`accepted`, `implemented`, `partial`, `closed`, or `superseded`). An empty proposal remains editable until it enters review and later settles. Because per-decision content is row-local, an accepted sibling's rationale cannot be revised through the template of a proposal whose other decisions are still in review.

  A principle replacement chain uses **immediate-successor semantics**. `replaced_by` names the next principle in the chain, not the terminal current principle. Thus `A → B → C` means A was replaced by B and B was later replaced by C; A continues to point to B. V14 enforces **acyclicity** — following successors never returns to a starting point — without requiring every successor to remain current.

  Freeze does **not** apply to `implementation_details`, `test_criteria`, and `open_points`, which evolve (or close) through ordinary commits. A proposal template's freeze is based on the computed proposal outcome; decision and alternative freezes are based on the owning decision's first settled status. These are distinct baselines and must not be conflated.

  `proposals.milestone` is mutable planning metadata, not frozen decision content. It may be revised after settlement and must never appear in the rendered content of a settled proposal.

  **Enforcement:** freeze of settled proposal templates, settled decision rows, all principle content, and alternatives of settled decisions is audited by `scripts/freeze_audit.sh`, a CI job comparing each frozen entity's content against its freeze-baseline commit in Git history (baseline definitions in Appendix B). Pass or fail with a diff; no discretion. Freeze is a history property, so its enforcement lives in the Git layer, not in V-queries.

- **R6 — All prose lives in the database.** Every exported document is a template row in `documents`: authored markdown containing framing prose and structure plus placeholders from the closed registry (§2.5). Decision rationale lives in `decisions.rationale`; alternatives, implementation details, and test criteria live in their respective tables. Implementation details and test criteria are shared records: neither has a proposal foreign key. An implementation detail's proposal context is derived through `decision_details → decisions → proposals`; a test criterion's context is derived through `detail_tests → implementation_details → decision_details → decisions → proposals`. Contract prose lives in contract templates. Tabular facts live in their tables. The supported reading modes are the rendered export (humans) and SQL extraction (agents); nobody is expected to read prose inside raw SQL, so its aesthetics there do not constrain the design. Chain of custody is preserved by the archive itself: the committed SQL files are Git-versioned like any Markdown file, giving template prose the same review trail and history as the old corpus.

- **R7 — Coverage.** Every governing decision (`accepted` or `implemented`) must be verifiable through at least one linked implementation detail that has at least one test criterion. Test criteria are linked **only** to implementation details; they are never linked directly to decisions. Every implementation detail must belong to at least one decision, and every test criterion must be linked to at least one implementation detail that in turn belongs to at least one decision. Enforced by V5, V6, and V12 (Appendix B). Process decisions are not exempt. Every governing process decision must have at least one linked test criterion of kind `documentation`, naming a reproducible verification procedure and the evidence by which successful completion is established. For a process decision, an implementation detail may describe an operational procedure, tool, or documentation mechanism through which the adopted process is carried out. A generic assertion such as "reviewed by maintainers" is insufficient unless it identifies the procedure and its evidence. V16 enforces the documentation-kind requirement.

- **R8 — The export covenant.** The committed SQL files in `db/export/` are always the product of `scripts/export_design_db.sql`, in table-dependency order, rows ordered by primary key — never of a tool's ad-hoc export. `db/schema.sql` is pure DDL; **all** data, including seeded `categories`, `people`, and `status_transitions` rows, lives in `db/export/`. Column types are INTEGER and TEXT only (no REAL: floating-point formatting is non-deterministic); dates are ISO-8601 TEXT and **must be real calendar dates** (schema CHECKs reject impossible dates such as 2026-13-45 via `date(x) IS x`). The schema requires SQLite ≥ 3.25.0 for window functions (`row_number()`). CI re-imports the committed files and re-runs the exporter; the diff must be **byte-identical** — identical down to every character — or the build fails, including template rows containing apostrophes, code fences, and embedded diagrams. A schema change that misses the exporter's column lists is a detected failure: CI compares the exporter's emitted column shape against `PRAGMA table_info` for every table.

- **R9 — Validation.** `PRAGMA foreign_keys = ON` is required on **every** database connection, not only CI and import: a **pragma** is a per-connection SQLite switch, and foreign-key enforcement is off by default, so `scripts/sqlite3.sh` wraps the CLI with the pragma set and maintainers use the wrapper. `PRAGMA recursive_triggers = ON` is also enabled by the wrapper as defense in depth, but REPLACE protection does not depend on it because the database-resident `BEFORE INSERT` guards are primary. The validation queries V1–V18 (Appendix B) must return zero rows. The render step must succeed with every template's placeholders resolved against the registry; an unresolved placeholder is a build failure. Filesystem checks confirm every `documents.path` render destination exists after rendering. Schema constraints (CHECK, FK, UNIQUE, trigger) carry what SQL can express row-locally; V1–V18 and the freeze audit carry the rest.

- **R10 — Governance of edits.** Only maintainers modify the committed database files. Anyone may propose: contributions arrive in any form — GitHub issues, mail, draft Markdown — but a draft is **input, not record**: a maintainer transcribes it into a template row plus governance rows, preserving attribution (`author`, and the draft file when the contributor wrote one). Every database revision presented to review is committed and pushed individually, and the merge policy preserves these commits. Commit granularity cannot be enforced and rests on the maintainer's discipline; intermediate preparation states need not be archived — the archive preserves what reviewers saw.

- **R11 — Migration and grandfathering.** Decisions made before this system existed enter with `origin = 'pre-corpus'`; their `rationale_ref` names an existing document and anchors into the document where the rationale actually lives. The reference syntax is `documents:<document-key>#<anchor-id>`; `<anchor-id>` is an explicit stable marker in the document template, not an inferred renderer-specific heading slug. No history is fabricated. Records created under LDP-0001 enter with `origin = 'proposal'`, their decision-level rationale transcribed into `decisions.rationale`, and their prose framing transcribed into proposal template rows. Their legacy files remain in the repository as historical artifacts, and citations by former LDP numbers keep resolving. **Legacy files are untouched in their decision content;** the single permitted exception is supersession metadata: on acceptance, the superseded record's front matter gains `superseded-by` and its status flips — the same exception LDP-0001 §4.1 already granted.

  **Migration seeding.** The migrated corpus must be validation-clean on day one: every migrated governing decision enters with implementation-detail rows and linked `test_criteria` rows extracted from its existing acceptance-criteria sections or other verification evidence, and `proposal_docs` is seeded only from each record's `docs-touched` front matter, and `proposal_implementation_paths` only from `implementation-touched`. The two lists are disjoint by meaning: documentation obligations versus implementation/configuration paths. Each test criterion is linked to an implementation detail; that detail is linked to every decision it verifies. Pre-corpus governing decisions (for example the ABI decisions) are not excused from coverage: their verification material sits in their source documents and is extracted in the same pass. Live traceability links found on rejected or withdrawn legacy decisions are removed during transcription, so day-one V7 cleanliness holds by construction.

  **Migration mapping.** One legacy proposal file may contain several independent decisions. Each separable decision in the legacy body becomes its own `decisions` row, keyed `ldp-NNNN-<slug>`, inheriting only the metadata slice that pertains to it.

  | Legacy information                                                                              | Destination                                                                                                       |
  | ----------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
  | Title, author, created                                                                          | `proposals`                                                                                                       |
  | Proposal framing prose (introduction, background, motivation, and other non-decision narrative) | `documents.template` on the proposal-kind document row                                                            |
  | `docs-touched`                                                                                  | `proposal_docs`                                                                                                   |
  | `implementation-touched`                                                                        | `proposal_implementation_paths`                                                                                   |
  | Decision summary and rationale                                                                  | `decisions.summary` / `decisions.rationale`                                                                       |
  | Proposal status                                                                                 | Per-decision status, based on explicit decision-level evidence; proposal-level status is supporting evidence only |
  | `scope`                                                                                         | Each split decision's own `category`                                                                              |
  | `decided`, `decided-by`, `implemented`                                                          | Per-decision metadata for the decisions they pertain to                                                           |
  | Alternatives                                                                                    | `alternatives`, with an explicit legacy-alternative-key → owning-decision-key mapping                             |
  | Open points                                                                                     | `open_points` + `open_points_decisions`                                                                           |
  | Acceptance criteria and verification evidence                                                   | `implementation_details` + `detail_tests` + `test_criteria`                                                       |
  | `supersedes`                                                                                    | `supersessions`, where applicable                                                                                 |
  | `milestone`                                                                                     | `proposals.milestone`                                                                                             |
  | Verification prose not mechanically testable                                                    | A `documentation` criterion naming its verification procedure and evidence                                        |

  Explicit decision-level status and metadata take precedence. If status must be inferred, it is derived from the recorded outcome and implementation evidence; proposal-level status is not copied mechanically to every split decision. Every inferred or uncertain assignment is identified in the migration manifest and reviewed. For each legacy file, the manifest lists the proposal row and all decision rows, implementation details, test criteria and their detail links, alternatives, and open points produced by transcription. Manifest completeness is reviewed; V1–V18 pass on migration day. Every legacy alternative has an explicit mapping to exactly one owning decision; the migration tool must not infer ownership from file order or proximity alone.

- **R12 — Open points.** Every unresolved question concerning one or more decisions is an `open_points` row, linked to its decisions m:n via `open_points_decisions`. Every open point is anchored to **at least one decision** (V9). A decision with no linked open point may be accepted or rejected freely; a decision with a linked open point in status `open` **cannot be accepted** (V8). Before acceptance, each linked open point must be in exactly one disposition: `resolved` (a concrete recorded answer, with date), `out-of-scope` (an explicit statement that the matter lies outside the contract), or `deferred` (re-homed as its own decision row via `deferred_to`). A deferred target must be outside the set of decisions to which the open point is already linked (V13). "To be determined later" is not a disposition. Open points are not frozen (R5): they exist to be closed.

## 4. Implementation boundary

This change touches: `db/` (new), `scripts/` (new: SQL exporter, document renderer, validation queries, freeze audit), CI configuration (validation, idempotence, exporter shape check, placeholder registry, rendering, freeze audit), all authored documents listed in §2.2 — `AGENTS.md`, `CONTRIBUTING.md`, `README.md`, `doc/ARCHITECTURE.md`, `doc/ABI_SPECIFICATION.md`, `doc/IR_SPECIFICATION.md`, `doc/lale.md`, `doc/stdlib.md`, `doc/terminology.md`, `doc/roadmap.md`, `doc/TODO.md`, `doc/advanced.md`, `doc/silent_errors_audit.md`, `doc/Lale Programmer Silent Errors.md`, and `doc/security/README.md` — become rendered exports; their prose moves into template rows, and their embedded decisions, implementation details, and verification criteria move into the corresponding database rows. `doc/lale.md` has an initial template row and rendered export; template refactoring is incremental — see O5. The change also touches the proposal corpus (migrated into rows and templates; rendered proposal documents use key-based filenames; legacy `LDP-NNNN` files remain untouched apart from the supersession-metadata exception in R11, and citations by former LDP numbers keep resolving to them).

It does not touch: the language, compiler, stdlib, or any code. It does not require creating records for undocumented decisions (O1 of LDP-0001 carries over: backfilling remains out of scope, and `origin` makes the tier visible). It does not rename, rewrite, or delete any legacy file's decision content.

## 5. Alternatives considered

| Alternative                                                          | Rejected because                                                                                                                                                                                                                                                                                                                                  |
| -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Flat-file corpus (LDP-0001)**                                      | The deficiencies in §1: whole-proposal status, single category per proposal, invisible drift, unanswerable coverage, dark rejected material, open points outside the record, prose tables drifting from their own records.                                                                                                                        |
| **Hosted database or issue tracker as record**                       | Vendor-owned, not part of the clone; `git clone` no longer yields the reasons. (Inherited from LDP-0001; the committed-SQL form removes the objection.)                                                                                                                                                                                           |
| **Partial amendments (`amends` relation)**                           | Cheap to write, costly for every future reader and tool: the current rule would need chain-replay; a second relation enlarges the discipline. (Inherited.)                                                                                                                                                                                        |
| **Relaxed supersession (several successors per predecessor)**        | A split means each successor restates only part of the old rule — a partial amendment wearing a mask. The chain is strict: `UNIQUE(predecessor)`. If a genuine split ever becomes necessary, a process decision must define the mechanism first (O6).                                                                                             |
| **Retirement-only principle replacement**                            | Retirement without a successor leaves no trace of which principle replaced which, weakening the chain of reasoning; `replaced_by` carries the supersession doctrine into the principles table at the cost of one column.                                                                                                                          |
| **Stored integer/surrogate keys and numbers**                        | Surrogates displace natural identity; stored numbers invite renumbering, and regenerated numbers make every external citation a time bomb. Numbers are renderings (R3).                                                                                                                                                                           |
| **Markdown corpus plus linter only**                                 | A linter detects format violations; it cannot join, filter, enforce referential integrity, or answer coverage queries. Detection stays weaker than enforcement.                                                                                                                                                                                   |
| **Plain `sqlite3 .dump` as committed form**                          | Row order is insertion order and varies across imports and versions; diffs degenerate into noise. The deterministic exporter (R8) is required.                                                                                                                                                                                                    |
| **Seed data in the schema file**                                     | Breaks the covenant: a fresh import would double-insert the seeded rows, and `db/export/` alone would no longer reconstruct the record. All data, seed included, lives on the export side (R8).                                                                                                                                                   |
| **Cascading foreign keys**                                           | Cascades enable silent destruction of rejected alternatives and open-point links — the very darkness §1 complains about — and permit the deletion R2 forbids. Restrictive FKs make every cited deletion and rename a mechanical refusal (R2).                                                                                                     |
| **Prose in standalone files, referenced by rows (the original R6)**  | Gives every prose block two homes (file and governing row) and earns nothing: the committed SQL files already provide Git chain of custody identical to Markdown files, and the two supported reading modes — rendered export and SQL extraction — make raw-SQL readability moot.                                                                 |
| **Fragment files plus an ordering table**                            | Every prose block acquires both a file and a row; document order is duplicated as a column; one template per document is simpler and edits in one place.                                                                                                                                                                                          |
| **Arbitrary SQL inside template placeholders**                       | Unauditable logic scattered across prose artifacts that CI cannot validate; the closed registry keeps every rendering backed by a view in `db/schema.sql`, and an unknown placeholder is a build failure.                                                                                                                                         |
| **Open points as an open/closed flag or prose table**                | A boolean collapses the three legitimate dispositions and erases the resolution evidence; prose §8 tables gave questions no identity and no link to decisions, leaving the acceptance-blocking rule unenforceable.                                                                                                                                |
| **Direct proposal anchor on open points**                            | The path open point → decision → proposal is always reachable with ordinary joins and is counted in `proposal_progress`; a second attachment path would blur the m:n graph and let questions float without a concrete decision they concern.                                                                                                      |
| **Revisable narratives of rejected proposals**                       | Rejected ideas often seed later proposals — but the later proposal writes its own template; it never needs to rewrite its ancestor's. Leaving the rejected narrative revisable would reproduce, in the new medium, the drift the system exists to prevent, and V10 chains those decisions' rationale anchors into exactly those templates.        |
| **Proposal-owned implementation details and test criteria**          | A single proposal FK cannot represent one implementation detail shared by decisions from different proposals, or one test criterion shared by several details. Proposal attribution is derived through the decision/detail/test relationships instead (R6–R7); the database does not attempt to detect semantically similar but distinct records. |
| **Editable accepted records**                                        | The rationale rewrites itself to agree with the present. (Inherited.)                                                                                                                                                                                                                                                                             |
| **Blanket process-category exemption from coverage**                 | The validation suite tests the machinery, not every conceivable process decision; each process decision links its own `documentation` criterion naming the verification mechanism (R7).                                                                                                                                                           |
| **Section-level anchor freezing inside editable proposal templates** | The audit would parse Markdown at every historical commit; heading renames look like content changes; restructuring one decision's sections risks tripping another's audit. Row-local rationale is simpler and mechanically exact (R5).                                                                                                           |
| **Proposal-granularity freeze of decision rationale**                | An accepted sibling's reasoning would stay revisable while another decision of the same proposal is in review — the drift hole this system exists to close (R5).                                                                                                                                                                                  |

## 6. Consequences

Benefits, directly: structural **single-homing** — each fact lives in exactly one place — so drift becomes a detectable stale export instead of an invisible paraphrase; referential integrity by construction (no dangling supersessions, no orphan rows, no silent cascades); per-decision status and category, so complex proposals advance part-wise and are categorized truthfully; coverage as a query; rejected alternatives surfaced as easily as accepted decisions; the open-point discipline of the old process becomes executable (V8, V9) instead of a prose hope; documents that cannot contradict the record — every table in a rendered document is a projection of validated rows; freeze that is audited mechanically (R5) instead of trusted; executable acceptance criteria (V1–V18 replace "document review" where the criterion is mechanical); and an agent-friendly interface — AI reviewers query the slice under review (`PRAGMA table_info`, category- and keyword-filtered selects, template extraction) instead of ingesting whole files, which saves tokens and improves review quality.

Costs, equally direct:

- **The export covenant must hold.** The committed SQL files are worthless as review artifacts if they are not deterministic; R8 and CI make this an invariant, but the discipline is real.
- **The render pipeline becomes load-bearing for all documentation.** Every prose edit travels through the database and a render step; documents are no longer hand-editable. When the pipeline breaks, documentation stalls. The provenance stamp converts silent data loss into an obvious mistake.
- **Intake friction.** Non-maintainer contributors cannot edit the record directly; a maintainer transcribes. For the current maintainer count this concentrates work.
- **SQL literacy becomes a contribution skill** the maintainers must carry.
- **Freeze auditing is Git archaeology.** `freeze_audit.sh` extracts frozen rows from historical commits and diffs them against the present; it is mechanical but it greps a row out of a committed SQL file across history, grubbier than a V-query. It is the honest price of freeze being a history property.
- **Migration effort exists once, now.** The project is young, records are few, and no external obligation constrains breaking changes — this is the cheapest moment this change will ever have, and the cost grows with every record added under the old system.

## 7. Acceptance criteria

| Requirement                                                                                                                                                                                   | Verification                                                                                                            |
| --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| `db/schema.sql` is pure DDL and imports cleanly with `PRAGMA foreign_keys = ON`                                                                                                               | `sqlite3 :memory: < db/schema.sql` exits 0                                                                              |
| SQLite version is at least 3.25.0                                                                                                                                                             | CI version check                                                                                                        |
| Fresh clone reconstructs the record: schema, then `db/export/`, in one import order, with no duplicate inserts                                                                                | CI import job                                                                                                           |
| Self-referencing principle replacements reconstruct regardless of slug order                                                                                                                  | Round-trip fixture with predecessor key sorting before successor                                                        |
| The schema rejects impossible dates (spot-check: `2026-13-45` insert fails)                                                                                                                   | Unit test                                                                                                               |
| NULL is rejected for every entity-table natural key                                                                                                                                           | Unit test attempts `INSERT ... (NULL, ...)` for every entity table                                                      |
| Entity keys cannot be updated, including unreferenced keys                                                                                                                                    | Unit test for every key-immutability trigger                                                                            |
| New decisions cannot be inserted directly in a status other than `draft`; imports reconstruct final states through a deterministic transition replay                                          | Unit tests; fresh-clone import fixture                                                                                  |
| Illegal status transitions are rejected, and the exact permitted transition set cannot be expanded, edited, or deleted                                                                        | Unit tests for transition trigger and immutable seed                                                                    |
| Status replay reconstructs all seven current statuses, including superseded decisions with and without prior implementation                                                                   | Import/reconstruction fixtures                                                                                          |
| The permitted status-transition seed is complete and the status-replay script is exported deterministically                                                                                   | V15 and exporter idempotence diff                                                                                       |
| V1–V18 (Appendix B) each return zero rows                                                                                                                                                     | CI job `validate_design_db`                                                                                             |
| V4a/V4b/V4c pass synthetic fixtures: valid A→B→C and multi-generation chains pass; cycles, rejected/withdrawn/draft/submitted dead ends, rejected successor, and unjustified predecessor fail | Unit tests                                                                                                              |
| V10 accepts valid one-character and multi-character document keys, and rejects malformed references, empty keys, empty anchors, and unknown documents                                         | Unit tests                                                                                                              |
| Every rationale reference uses an explicit stable anchor marker; missing document, missing anchor, and duplicate anchor fail the build                                                        | Renderer tests                                                                                                          |
| Proposal-born decisions cannot set `rationale_ref`; pre-corpus decisions cannot set `rationale`; governing decisions still satisfy V10                                                        | CHECK and V10 positive/negative fixtures                                                                                |
| Protected-table `INSERT OR REPLACE` and `ON CONFLICT DO UPDATE` attempts are rejected before implicit deletion; explicit permitted UPDATE succeeds                                            | SQLite trigger fixtures with `recursive_triggers` ON and OFF                                                            |
| Alternatives cannot be inserted, updated, or deleted after their owning decision enters any settled state, including rejected and withdrawn                                                   | Trigger unit tests; import fixture confirms alternatives load before status replay                                      |
| One implementation detail can be linked to decisions from different proposals, and one test criterion can be linked to multiple implementation details                                        | Cross-proposal many-to-many fixture; foreign-key check                                                                  |
| Every test criterion is linked indirectly to at least one decision through an implementation detail                                                                                           | V12 returns zero rows; orphan-criterion fixture fails                                                                   |
| A deferred open point cannot target one of its already-linked decisions                                                                                                                       | V13 returns zero rows; negative fixture fails                                                                           |
| `principles.replaced_by` chains use immediate-successor semantics and are acyclic                                                                                                             | A→B→C fixture passes; a cycle fails V14                                                                                 |
| Every governing process decision has a documentation-kind criterion; human review confirms that it identifies a reproducible procedure and its evidence                                       | V16 plus positive/negative SQLite fixtures for kind; human review for substance                                         |
| Proposal templates contain framing only; decision rationale and other record content render from placeholders                                                                                 | Document review                                                                                                         |
| Every migrated governing decision carries implementation details linked to test criteria extracted from acceptance criteria or other verification evidence; pre-corpus decisions included     | V5, V6, and V12 return zero rows on migration day                                                                       |
| Migration manifest is complete for every legacy file and its produced proposal, decisions, criteria, alternatives, and open points                                                            | Manifest review                                                                                                         |
| Every legacy proposal with `implementation-touched` front matter has matching `proposal_implementation_paths` rows, with no path silently omitted or reclassified as documentation            | Migration-manifest comparison and an SQL **anti-join** (a query that finds rows with no matching row on the other side) |
| Migration status and rationale mappings are reviewed per decision; inferred assignments are identified                                                                                        | Migration manifest review                                                                                               |
| No live traceability links remain on migrated rejected/withdrawn decisions                                                                                                                    | V7 returns zero rows on migration day                                                                                   |
| No governing decision retains an unresolved open point                                                                                                                                        | V8 returns zero rows                                                                                                    |
| Every open point is anchored to at least one decision                                                                                                                                         | V9 returns zero rows                                                                                                    |
| Every governing decision carries recorded rationale (proposal-born: non-empty column; pre-corpus: existing document target)                                                                   | V10 returns zero rows; renderer validates anchors                                                                       |
| Re-export equals the committed files, byte-identical                                                                                                                                          | CI idempotence diff is empty                                                                                            |
| Exporter column shape matches `PRAGMA table_info` for every table                                                                                                                             | CI shape check                                                                                                          |
| Template **round trip** — export, re-import, export again — preserves bytes, including apostrophes, code fences, and embedded diagrams                                                        | CI idempotence diff on `db/export/documents.sql`                                                                        |
| Every template placeholder resolves against the closed registry                                                                                                                               | Render succeeds; unknown placeholder fails the build                                                                    |
| Placeholders inside fenced code blocks are not substituted                                                                                                                                    | Renderer unit test                                                                                                      |
| Every `documents.path` render destination exists                                                                                                                                              | CI filesystem check after rendering                                                                                     |
| `doc/lale.md` has a `documents` row from initial migration; authored prose and appendix placement live in its template while the register is generated                                        | Migration manifest and rendered-document inspection                                                                     |
| Freeze audit passes against the defined first-commit baselines                                                                                                                                | CI `freeze_audit.sh`                                                                                                    |
| Proposal document baseline is established only when a proposal first enters a settled, non-editable state; `empty` and `in-review` remain editable                                            | Synthetic Git-history test                                                                                              |
| Accepted→implemented, rejection, withdrawal, and supersession transitions do not reset the first-settlement freeze baseline                                                                   | Synthetic Git-history test                                                                                              |
| Settled decisions, their alternatives, and settled proposal documents cannot be deleted; REPLACE cannot overwrite protected identities through any PRIMARY KEY or UNIQUE conflict             | SQLite trigger fixtures with recursive_triggers both ON and OFF                                                         |
| Empty and in-review proposals remain deletable after their child rows and restrictive references have been removed                                                                            | SQLite deletion fixture with foreign keys enabled                                                                       |
| `categories` and `people` seed rows match the normative seed section on a fresh clone                                                                                                         | Seed import fixture; V16 with the seeded `process` category                                                             |
| Every permitted placeholder is listed in the closed registry with its backing source and ordering                                                                                             | Registry review; unknown/malformed placeholder fixture                                                                  |
| Export pipeline includes `people.sql`, `alternatives.sql`, and `supersessions.sql` and reconstructs cleanly                                                                                   | CI idempotence diff; fresh-clone import job                                                                             |
| Every authored document listed in §2.2 (excluding legacy `LDP-NNNN` files) has a `documents` row and a rendered export with a provenance stamp                                                | Migration manifest and document review                                                                                  |
| Rendered documents of migrated proposals differ from their legacy files only by the provenance stamp and the explicitly defined row-rendering transformation                                  | Diff review                                                                                                             |
| Legacy `LDP-NNNN` files are unchanged except permitted supersession front matter                                                                                                              | Git diff review                                                                                                         |
| `ABI_SPECIFICATION.md` renders from a template; normative layout content is byte-identical modulo the stamp                                                                                   | Diff                                                                                                                    |
| Generated documents carry provenance stamps                                                                                                                                                   | Document review                                                                                                         |
| `LDP-0001` shows `superseded-by: LDP-0010` after acceptance                                                                                                                                   | File inspection                                                                                                         |

## 8. Open points

| #   | Open point                                                                                  | State                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --- | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| O1  | Controlled keyword taxonomy for agent queries                                               | Out of scope — keywords are free-form; a controlled vocabulary would be its own record.                                                                                                                                                                                                                                                                                                                                  |
| O2  | Tool-assisted intake (issue templates or a bot creating draft input from contributor forms) | Out of scope — maintainer transcription suffices; automation can be proposed later.                                                                                                                                                                                                                                                                                                                                      |
| O3  | Renaming legacy `LDP-NNNN` files to key-based names                                         | Out of scope — legacy files remain untouched (decision content per R11); citations by former LDP numbers keep resolving.                                                                                                                                                                                                                                                                                                 |
| O4  | Self-application: this record's own front matter and number                                 | Resolved — see the Self-application note; the file is transcribed into the database like every other migrated record and remains a permanent historical artifact of the old process.                                                                                                                                                                                                                                     |
| O5  | Conversion order for legacy authored documents (`doc/lale.md` first)                        | Resolved — `doc/lale.md` receives a `documents` row in the initial migration and is rendered as an export from that point. Its complete authored content is stored as the initial template, with a placeholder for the generated decision-register appendix. The template may be refactored into finer-grained placeholders incrementally, but neither its prose nor its document identity is ever outside the database. |
| O6  | Supersession splits: one predecessor needing two successors                                 | Out of scope — the chain is strict (`UNIQUE(predecessor)`); if a genuine split becomes necessary, a process decision must define the mechanism (splitting the predecessor, a new `variants` relation, or rescinding the strictness).                                                                                                                                                                                     |
| O7  | Recording verification execution results inside the database                                | Out of scope — CI history is the evidence store; `implemented` is the attestation that links to it (R4). A verification-results table can be its own record if the attestation link proves too thin.                                                                                                                                                                                                                     |
| O8  | Principle-to-decision provenance and reliance relation                                      | Deferred — `principle_decisions` is not part of the initial schema. Add it only through a separate proposal that supplies populated migration mappings, precise `established`/`relied-on` semantics, validation, and acceptance tests.                                                                                                                                                                                   |

## Revision 9 changes

Revision 9 makes the prose educative per `AGENTS.md`: specialist terms — schema, DDL, view, trigger, CHECK constraint, index, natural key, surrogate key, foreign key, idempotence, byte-identical, pragma, REPLACE/UPSERT, CTE, acyclicity, freeze baseline, fixture, Mermaid — are introduced in plain language before their formal use. No structural, schema, validation, or acceptance-criteria change is made; code blocks are untouched.

## Revision 10 changes

Revision 10 applies the review fixes. Editorially, it renames the file to the LDP-0001 filename form, corrects the Appendix E reference, repairs the §5 table row, adds the missing `PROPOSAL_IMPLEMENTATION_PATHS` edge to Appendix E, and adds `scripts/sqlite3.sh` to the repository layout. In scope, every authored document listed in §2.2 becomes a rendered export (no hand-maintained prose exception, including `CONTRIBUTING.md` and `README.md`), with `docs-touched` and the implementation boundary updated accordingly. It also adds the normative initial seed rows (`people`, `categories`, `status_transitions`), defines the closed placeholder registry, completes the exporter with `people.sql`, `alternatives.sql`, and `supersessions.sql`, and adds matching acceptance criteria.

## Appendix A — Normative schema (`db/schema.sql`)

Pure DDL: tables, views, triggers. **No data** — the `categories`, `people`, and `status_transitions` seeds live in `db/export/` (R8). No foreign key cascades anywhere: the default `NO ACTION` behaves restrictively and enforces R2 (cited rows cannot be deleted). SQLite does not imply `NOT NULL` for `TEXT PRIMARY KEY`; the constraint is stated explicitly on every entity table. The schema requires SQLite ≥ 3.25.0 (window functions for `row_number()`).

A **CHECK** constraint is a rule written on a column that the database refuses to violate on insert or update; an **index** is a lookup structure created over one or more columns to speed reads. Date validation uses `date(x) IS x` throughout: for an impossible date, `date()` returns NULL, and the `IS` comparison is false — unlike `=`, whose NULL result SQLite treats as a satisfied CHECK.

```sql
PRAGMA foreign_keys = ON;

-- Types are INTEGER and TEXT only. Dates are ISO-8601 TEXT and must be
-- real calendar dates. Entity keys are immutable slugs matching [a-z0-9-],
-- non-empty; never renamed, supersede instead. Relationship tables use composite keys.

CREATE TABLE people (
  handle TEXT NOT NULL PRIMARY KEY
         CHECK (length(handle) > 0 AND handle NOT GLOB '*[^a-z0-9-]*'),
  name   TEXT NOT NULL,
  role   TEXT
);

CREATE TABLE categories (
  key         TEXT NOT NULL PRIMARY KEY
              CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  description TEXT NOT NULL
);

-- Exported documents. Each row is a TEMPLATE: authored markdown with the
-- document's prose, headings, and structure, plus placeholders drawn from
-- the export script's closed registry (§2.5). All prose lives here (R6).
-- The rendered file at `path` is an export with a provenance stamp.
CREATE TABLE documents (
  key      TEXT NOT NULL PRIMARY KEY
           CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  path     TEXT NOT NULL UNIQUE,   -- render destination, e.g. 'doc/ARCHITECTURE.md'
  title    TEXT NOT NULL,
  kind     TEXT NOT NULL CHECK (kind IN
           ('contract','spec','guide','proposal','register')),
  template TEXT NOT NULL           -- markdown: prose + {{placeholders}}
);

CREATE TABLE proposals (
  key      TEXT NOT NULL PRIMARY KEY
           CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  title    TEXT NOT NULL,
  author   TEXT NOT NULL REFERENCES people(handle),
  created  TEXT NOT NULL
           CHECK (created GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                  AND date(created) IS created),
  document TEXT NOT NULL REFERENCES documents(key), -- the rendered proposal doc;
  milestone TEXT                         -- mutable planning metadata; never rendered after settlement (R5)
);                                                 -- 1:1, enforced below

-- R3: created is mechanically immutable — a single date edit would
-- renumber every later proposal. This is the only immutability trigger
-- by design: only proposals.created feeds proposals_numbered; the other
-- created columns are informational.

-- 1:1 between proposals and their documents.
CREATE UNIQUE INDEX proposals_document_unique ON proposals(document);

CREATE TABLE proposal_docs (
  proposal TEXT NOT NULL REFERENCES proposals(key),
  doc_path TEXT NOT NULL,
  PRIMARY KEY (proposal, doc_path)
);

-- Repository paths changed by implementation/configuration work, distinct from
-- documentation obligations recorded in proposal_docs.
CREATE TABLE proposal_implementation_paths (
  proposal TEXT NOT NULL REFERENCES proposals(key),
  path     TEXT NOT NULL,
  PRIMARY KEY (proposal, path)
);

CREATE TABLE principles (
  key         TEXT NOT NULL PRIMARY KEY
              CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  principle   TEXT NOT NULL,
  rationale   TEXT NOT NULL,
  category    TEXT REFERENCES categories(key),
  status      TEXT NOT NULL CHECK (status IN ('current','retired')),
  created     TEXT NOT NULL
              CHECK (created GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                     AND date(created) IS created),
  replaced_by TEXT REFERENCES principles(key),
  -- replaced_by always names the immediate successor in a replacement chain.
  -- A predecessor must be retired to point to a successor; retirement without
  -- a successor is permitted when guidance simply ceases to be true.
  CHECK ((status = 'retired') >= (replaced_by IS NOT NULL))
);

-- Principle-to-decision provenance is deliberately deferred (O8).

CREATE TABLE decisions (
  key           TEXT NOT NULL PRIMARY KEY
                CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  summary       TEXT NOT NULL,
  category      TEXT NOT NULL REFERENCES categories(key),
  status        TEXT NOT NULL CHECK (status IN
                ('draft','submitted','accepted',
                 'rejected','withdrawn','implemented','superseded')),
  origin        TEXT NOT NULL CHECK (origin IN ('proposal','pre-corpus')),
  proposal      TEXT REFERENCES proposals(key),
  owner         TEXT REFERENCES people(handle),
  decided_by    TEXT REFERENCES people(handle),
  created       TEXT NOT NULL
                CHECK (created GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                       AND date(created) IS created),
  decided       TEXT CHECK (decided IS NULL
                OR (decided GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                    AND date(decided) IS decided)),
  implemented   TEXT CHECK (implemented IS NULL
                OR (implemented GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                    AND date(implemented) IS implemented)),
  keywords      TEXT,
  rationale     TEXT,              -- decision-level why; freezes with the row (R5)
  -- rationale_ref is used for pre-corpus decisions to point to the document
  -- containing their historical rationale; proposal-born decisions use rationale.
  rationale_ref TEXT CHECK (rationale_ref IS NULL OR
                rationale_ref GLOB 'documents:*#*'),
  CHECK ((origin = 'proposal') = (proposal IS NOT NULL)),
  CHECK (origin <> 'proposal' OR rationale_ref IS NULL),
  CHECK (origin <> 'pre-corpus' OR rationale IS NULL),
  CHECK (status IN ('draft','submitted')
         OR (decided IS NOT NULL AND decided_by IS NOT NULL)),
  CHECK (status NOT IN ('draft','submitted')
         OR (decided IS NULL AND decided_by IS NULL)),
  CHECK (status <> 'implemented' OR implemented IS NOT NULL),
  CHECK (implemented IS NULL OR status IN ('implemented','superseded'))
);

-- Permitted decision status transitions. The exact set is seeded from
-- db/export/status_transitions.sql. Only these pairs may be inserted;
-- existing rows cannot be updated or deleted.
CREATE TABLE status_transitions (
  from_status TEXT NOT NULL CHECK (from_status IN
                ('draft','submitted','accepted','rejected','withdrawn','implemented','superseded')),
  to_status   TEXT NOT NULL CHECK (to_status IN
                ('draft','submitted','accepted','rejected','withdrawn','implemented','superseded')),
  PRIMARY KEY (from_status, to_status)
);



-- The status-transition vocabulary is fixed. This also protects terminal
-- statuses from being made non-terminal by adding new reference rows.



CREATE TABLE alternatives (
  key       TEXT NOT NULL PRIMARY KEY
            CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  decision  TEXT NOT NULL REFERENCES decisions(key),
  kind      TEXT NOT NULL CHECK (kind IN ('rejected','also-considered')),
  summary   TEXT NOT NULL,
  rationale TEXT NOT NULL,
  created   TEXT NOT NULL
            CHECK (created GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                   AND date(created) IS created)
);

-- Alternatives must exist before their decision freezes. This guarantees
-- that the owner's first frozen commit is also a valid alternative baseline.



-- Open points: unresolved questions, each anchored to at least one
-- decision. Disposition vocabulary: a question is open, resolved,
-- explicitly out of scope, or deferred into its own decision row.
-- Not frozen: they exist to be closed (R12).
CREATE TABLE open_points (
  key         TEXT NOT NULL PRIMARY KEY
              CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  question    TEXT NOT NULL,
  status      TEXT NOT NULL CHECK (status IN
              ('open','resolved','out-of-scope','deferred')),
  raised_by   TEXT REFERENCES people(handle),
  created     TEXT NOT NULL
              CHECK (created GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                     AND date(created) IS created),
  resolved    TEXT CHECK (resolved IS NULL
              OR (resolved GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                  AND date(resolved) IS resolved)),
  resolution  TEXT,                    -- the concrete answer, or the
                                       -- explicit out-of-scope statement
  deferred_to TEXT REFERENCES decisions(key),
  -- resolved and out-of-scope require recorded evidence; deferred requires
  -- a successor decision; open requires neither.
  CHECK ((status IN ('resolved','out-of-scope')) = (resolution IS NOT NULL)),
  CHECK ((status = 'deferred') = (deferred_to IS NOT NULL)),
  CHECK (status <> 'resolved' OR resolved IS NOT NULL),
  CHECK (status <> 'open' OR resolved IS NULL)
);

CREATE TABLE open_points_decisions (
  decision   TEXT NOT NULL REFERENCES decisions(key),
  open_point TEXT NOT NULL REFERENCES open_points(key),
  PRIMARY KEY (decision, open_point)
);

CREATE TABLE implementation_details (
  key      TEXT NOT NULL PRIMARY KEY
           CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  detail   TEXT NOT NULL,
  created  TEXT NOT NULL
           CHECK (created GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                  AND date(created) IS created),
  keywords TEXT
);

CREATE TABLE test_criteria (
  key       TEXT NOT NULL PRIMARY KEY
            CHECK (length(key) > 0 AND key NOT GLOB '*[^a-z0-9-]*'),
  criterion TEXT NOT NULL,
  kind      TEXT NOT NULL CHECK (kind IN ('acceptance','regression','documentation')),
  created   TEXT NOT NULL
            CHECK (created GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                   AND date(created) IS created)
);

CREATE TABLE decision_details (
  decision TEXT NOT NULL REFERENCES decisions(key),
  detail   TEXT NOT NULL REFERENCES implementation_details(key),
  PRIMARY KEY (decision, detail)
);

CREATE TABLE detail_tests (
  detail TEXT NOT NULL REFERENCES implementation_details(key),
  test   TEXT NOT NULL REFERENCES test_criteria(key),
  PRIMARY KEY (detail, test)
);

-- The replacement chain. STRICT: at most one successor per predecessor
-- (R5 full restatement; a split is a partial amendment in disguise, O6).
CREATE TABLE supersessions (
  predecessor TEXT NOT NULL REFERENCES decisions(key),
  successor   TEXT NOT NULL REFERENCES decisions(key),
  created     TEXT NOT NULL
              CHECK (created GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                     AND date(created) IS created),
  PRIMARY KEY (predecessor, successor),
  CHECK (predecessor <> successor)
);

CREATE UNIQUE INDEX supersessions_predecessor_unique ON supersessions(predecessor);

-- A predecessor has exactly one immutable successor. Check the actual unique
-- conflict target (predecessor), so REPLACE and UPSERT cannot rewrite the edge.




-- REPLACE protection. These guards fire before conflict resolution, so they
-- do not depend on PRAGMA recursive_triggers. No sanctioned workflow uses
-- REPLACE or UPSERT on these identity-bearing tables; explicit UPDATE is used.
-- Check every uniqueness target, including alternate UNIQUE constraints.





-- Settled records cannot be deleted. Restrictive foreign keys additionally
-- protect cited rows; these triggers protect settled rows even when unreferenced.
-- An in-review proposal cannot be deleted while its draft/submitted decision rows
-- reference it; an empty proposal remains deletable.




-- Entity natural keys are immutable even while unreferenced (R2).
CREATE TRIGGER people_key_immutable BEFORE UPDATE ON people
FOR EACH ROW WHEN old.handle <> new.handle BEGIN
  SELECT RAISE(ABORT, 'people.handle is immutable (R2)'); END;

CREATE TRIGGER categories_key_immutable BEFORE UPDATE ON categories
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'categories.key is immutable (R2)'); END;

CREATE TRIGGER documents_key_immutable BEFORE UPDATE ON documents
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'documents.key is immutable (R2)'); END;

CREATE TRIGGER proposals_key_immutable BEFORE UPDATE ON proposals
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'proposals.key is immutable (R2)'); END;

CREATE TRIGGER principles_key_immutable BEFORE UPDATE ON principles
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'principles.key is immutable (R2)'); END;

CREATE TRIGGER decisions_key_immutable BEFORE UPDATE ON decisions
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'decisions.key is immutable (R2)'); END;

CREATE TRIGGER alternatives_key_immutable BEFORE UPDATE ON alternatives
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'alternatives.key is immutable (R2)'); END;

CREATE TRIGGER open_points_key_immutable BEFORE UPDATE ON open_points
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'open_points.key is immutable (R2)'); END;

CREATE TRIGGER implementation_details_key_immutable BEFORE UPDATE ON implementation_details
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'implementation_details.key is immutable (R2)'); END;

CREATE TRIGGER test_criteria_key_immutable BEFORE UPDATE ON test_criteria
FOR EACH ROW WHEN old.key <> new.key BEGIN
  SELECT RAISE(ABORT, 'test_criteria.key is immutable (R2)'); END;

-- Derived facts are never stored.

-- Proposal numbers: not stored, generated here. Preference = one line.
CREATE VIEW proposals_numbered AS
SELECT row_number() OVER (ORDER BY p.created, p.key) AS number,
       p.key, p.title, p.author, p.created, d.path AS export_path
FROM proposals p
JOIN documents d ON d.key = p.document;

-- Whole-proposal status: derived, slowest decision wins, honest outcomes.
-- Label readings:
--   empty        no decisions
--   superseded   every decision superseded (the proposal lives in its successors)
--   in-review    at least one decision still draft or submitted
--   closed       no governing decisions at all (all rejected/withdrawn)
--   implemented  every decision implemented
--   partial      governing decisions plus rejected/withdrawn ones (mixed outcome)
--   accepted     all remaining decisions govern
CREATE VIEW proposal_progress AS
SELECT p.key,
       p.title,
       COUNT(d.key)                                 AS decisions,
       SUM(d.status IN ('accepted','implemented')) AS decided,
       SUM(d.status = 'implemented')               AS implemented,
       SUM(d.status IN ('draft','submitted'))      AS open_decisions,
       (SELECT COUNT(DISTINCT op.key)
          FROM open_points op
          JOIN open_points_decisions oxd ON oxd.open_point = op.key
          JOIN decisions dd              ON dd.key = oxd.decision
         WHERE dd.proposal = p.key
           AND op.status = 'open')                  AS open_points,
       CASE
         WHEN COUNT(d.key) = 0                                   THEN 'empty'
         WHEN SUM(d.status = 'superseded') = COUNT(d.key)         THEN 'superseded'
         WHEN SUM(d.status IN ('draft','submitted')) > 0          THEN 'in-review'
         WHEN SUM(d.status IN ('accepted','implemented')) = 0    THEN 'closed'
         WHEN SUM(d.status = 'implemented') = COUNT(d.key)        THEN 'implemented'
         WHEN SUM(d.status IN ('rejected','withdrawn')) > 0      THEN 'partial'
         ELSE 'accepted'
       END AS status
FROM proposals p
LEFT JOIN decisions d ON d.proposal = p.key
GROUP BY p.key
ORDER BY p.created;

-- The clean set: what governs right now.
CREATE VIEW current_decisions AS
SELECT d.key, d.summary, d.category, d.status, d.keywords,
       p.key AS proposal
FROM decisions d
LEFT JOIN proposals p ON p.key = d.proposal
WHERE d.status IN ('accepted','implemented')
ORDER BY d.category, d.key;



-- Triggers are declared after all tables and derived views so every dependency
-- is defined before trigger creation.
CREATE TRIGGER proposals_created_immutable
BEFORE UPDATE ON proposals
FOR EACH ROW
WHEN old.created <> new.created
BEGIN
  SELECT RAISE(ABORT, 'proposals.created is immutable (R3)');
END;

CREATE TRIGGER decisions_initial_status_valid
BEFORE INSERT ON decisions
FOR EACH ROW
WHEN new.status <> 'draft'
BEGIN
  SELECT RAISE(ABORT, 'new decisions must start as draft');
END;

CREATE TRIGGER decisions_status_transition_valid
BEFORE UPDATE OF status ON decisions
FOR EACH ROW
WHEN old.status <> new.status
BEGIN
  SELECT RAISE(ABORT, 'illegal status transition')
  WHERE NOT EXISTS (SELECT 1 FROM status_transitions
                     WHERE from_status = old.status
                       AND to_status = new.status);
END;

CREATE TRIGGER status_transitions_insert_valid
BEFORE INSERT ON status_transitions
FOR EACH ROW
WHEN NOT (
  (new.from_status = 'draft' AND new.to_status IN ('submitted','withdrawn')) OR
  (new.from_status = 'submitted' AND new.to_status IN ('accepted','rejected','withdrawn')) OR
  (new.from_status = 'accepted' AND new.to_status IN ('implemented','superseded')) OR
  (new.from_status = 'implemented' AND new.to_status = 'superseded')
)
BEGIN
  SELECT RAISE(ABORT, 'unsupported status transition');
END;

CREATE TRIGGER status_transitions_update_forbidden
BEFORE UPDATE ON status_transitions
FOR EACH ROW
BEGIN
  SELECT RAISE(ABORT, 'status transition set is immutable');
END;

CREATE TRIGGER status_transitions_delete_forbidden
BEFORE DELETE ON status_transitions
FOR EACH ROW
BEGIN
  SELECT RAISE(ABORT, 'status transition set is immutable');
END;

CREATE TRIGGER alternatives_insert_before_freeze
BEFORE INSERT ON alternatives
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM decisions d WHERE d.key = new.decision
             AND d.status IN ('accepted','implemented','superseded','rejected','withdrawn'))
BEGIN
  SELECT RAISE(ABORT, 'cannot add an alternative after decision freeze');
END;

CREATE TRIGGER alternatives_update_before_freeze
BEFORE UPDATE ON alternatives
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM decisions d WHERE d.key = old.decision
             AND d.status IN ('accepted','implemented','superseded','rejected','withdrawn'))
  OR EXISTS (SELECT 1 FROM decisions d WHERE d.key = new.decision
             AND d.status IN ('accepted','implemented','superseded','rejected','withdrawn'))
BEGIN
  SELECT RAISE(ABORT, 'cannot modify an alternative after decision freeze');
END;

CREATE TRIGGER alternatives_delete_after_freeze
BEFORE DELETE ON alternatives
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM decisions d WHERE d.key = old.decision
             AND d.status IN ('accepted','implemented','superseded','rejected','withdrawn'))
BEGIN
  SELECT RAISE(ABORT, 'cannot delete an alternative after decision freeze');
END;

-- The conflict target is UNIQUE(predecessor), not the composite primary key.
-- Any existing predecessor therefore blocks a second edge, including a duplicate pair.
CREATE TRIGGER supersessions_no_replace
BEFORE INSERT ON supersessions
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM supersessions WHERE predecessor = new.predecessor)
BEGIN
  SELECT RAISE(ABORT, 'supersessions identity conflict: REPLACE/UPSERT is forbidden');
END;

CREATE TRIGGER supersessions_update_forbidden
BEFORE UPDATE ON supersessions
FOR EACH ROW
BEGIN
  SELECT RAISE(ABORT, 'supersession edges are immutable');
END;

CREATE TRIGGER supersessions_delete_forbidden
BEFORE DELETE ON supersessions
FOR EACH ROW
BEGIN
  SELECT RAISE(ABORT, 'supersession edges are immutable');
END;

CREATE TRIGGER documents_no_replace
BEFORE INSERT ON documents
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM documents WHERE key = new.key OR path = new.path)
BEGIN
  SELECT RAISE(ABORT, 'documents identity conflict: REPLACE/UPSERT is forbidden');
END;

CREATE TRIGGER proposals_no_replace
BEFORE INSERT ON proposals
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM proposals WHERE key = new.key OR document = new.document)
BEGIN
  SELECT RAISE(ABORT, 'proposals identity conflict: REPLACE/UPSERT is forbidden');
END;

CREATE TRIGGER principles_no_replace
BEFORE INSERT ON principles
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM principles WHERE key = new.key)
BEGIN
  SELECT RAISE(ABORT, 'principles identity conflict: REPLACE/UPSERT is forbidden');
END;

CREATE TRIGGER decisions_no_replace
BEFORE INSERT ON decisions
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM decisions WHERE key = new.key)
BEGIN
  SELECT RAISE(ABORT, 'decisions identity conflict: REPLACE/UPSERT is forbidden');
END;

CREATE TRIGGER alternatives_no_replace
BEFORE INSERT ON alternatives
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM alternatives WHERE key = new.key)
BEGIN
  SELECT RAISE(ABORT, 'alternatives identity conflict: REPLACE/UPSERT is forbidden');
END;

CREATE TRIGGER principles_delete_forbidden
BEFORE DELETE ON principles
FOR EACH ROW
BEGIN
  SELECT RAISE(ABORT, 'principle content is frozen from insertion (R5)');
END;

CREATE TRIGGER decisions_delete_after_settlement
BEFORE DELETE ON decisions
FOR EACH ROW
WHEN old.status IN ('accepted','implemented','superseded','rejected','withdrawn')
BEGIN
  SELECT RAISE(ABORT, 'settled decisions cannot be deleted (R2/R5)');
END;

CREATE TRIGGER proposals_delete_after_settlement
BEFORE DELETE ON proposals
FOR EACH ROW
WHEN EXISTS (SELECT 1 FROM proposal_progress pp WHERE pp.key = old.key
             AND pp.status IN ('accepted','implemented','partial','closed','superseded'))
BEGIN
  SELECT RAISE(ABORT, 'settled proposals cannot be deleted (R2/R5)');
END;

CREATE TRIGGER documents_delete_after_settlement
BEFORE DELETE ON documents
FOR EACH ROW
WHEN EXISTS (
  SELECT 1 FROM proposals p
  JOIN proposal_progress pp ON pp.key = p.key
  WHERE p.document = old.key
    AND pp.status IN ('accepted','implemented','partial','closed','superseded')
)
BEGIN
  SELECT RAISE(ABORT, 'settled proposal documents cannot be deleted (R2/R5)');
END;

-- All unresolved questions of a proposal, via its decisions.
-- (Representative agent-facing query; kept here for documentation.)
--   SELECT op.key, op.question, op.created, d.key AS decision, d.status
--     FROM open_points op
--     JOIN open_points_decisions oxd ON oxd.open_point = op.key
--     JOIN decisions d               ON d.key = oxd.decision
--    WHERE d.proposal = 'lexicon-key-order'
--      AND op.status = 'open';
```

### Normative initial seed rows (`db/export/`)

`db/schema.sql` contains no data. Every fresh clone must contain the following initial reference rows, exported by the exporter like every other data row:

```sql
INSERT INTO people (handle, name, role) VALUES
  ('kagan-kayal', 'Kağan Kayal', 'maintainer');

INSERT INTO categories (key, description) VALUES
  ('abi', 'ABI and extern-boundary contracts'),
  ('language', 'Language syntax, semantics, and type system'),
  ('process', 'Design-record and project process'),
  ('stdlib', 'Standard library and public API'),
  ('tooling', 'Tooling, LSP, build, and developer workflow');

INSERT INTO status_transitions (from_status, to_status) VALUES
  ('draft', 'submitted'),
  ('draft', 'withdrawn'),
  ('submitted', 'accepted'),
  ('submitted', 'rejected'),
  ('submitted', 'withdrawn'),
  ('accepted', 'implemented'),
  ('accepted', 'superseded'),
  ('implemented', 'superseded');
```

The `categories` rows are the initial design-space vocabulary (`abi` supports the `{{register:abi}}` registry example; `process` is required by V16). V15 verifies the complete `status_transitions` seed.

## Appendix B — Validation queries (`scripts/validation_queries.sql`) and freeze baselines

Each query must return zero rows. CI runs them after import with `PRAGMA foreign_keys = ON`. V1 and V2 duplicate the `decisions` CHECKs by design: defense-in-depth — they exist to catch direct database surgery that bypasses schema constraints, not ordinary inserts, which the CHECKs already refuse. Several queries use SQL's `WITH RECURSIVE` construct — a **common table expression (CTE)**, a named subquery made recursive so it can follow a chain (here, supersessions) or detect a cycle. V14's **acyclicity** check (following successors never returns to a starting point) is the deepest of these.

```sql
-- V1. Post-review statuses require decision metadata.
SELECT key FROM decisions
 WHERE status NOT IN ('draft','submitted')
   AND (decided IS NULL OR decided_by IS NULL);

-- V2. Implemented decisions require a delivery date.
SELECT key FROM decisions
 WHERE status = 'implemented' AND implemented IS NULL;

-- V18. An implementation date is valid only while implemented or superseded.
-- The latter includes decisions implemented before they were superseded.
SELECT key FROM decisions
 WHERE implemented IS NOT NULL
   AND status NOT IN ('implemented','superseded');

-- V3. Every superseded decision must be a predecessor somewhere.
SELECT key FROM decisions
 WHERE status = 'superseded'
   AND key NOT IN (SELECT predecessor FROM supersessions);

-- V4a. Every predecessor in the supersession relation must itself be
-- superseded. A relationship cannot exist without the predecessor state.
SELECT s.predecessor, s.successor
  FROM supersessions s
  JOIN decisions pred ON pred.key = s.predecessor
 WHERE pred.status <> 'superseded';

-- V4b. Every successor must be governing or superseded onward.
-- A successor that is draft, submitted, rejected, or withdrawn
-- justifies nothing.
SELECT s.predecessor, s.successor
  FROM supersessions s
  JOIN decisions succ ON succ.key = s.successor
 WHERE succ.status NOT IN ('accepted','implemented','superseded');

-- V4c. Termination and acyclicity: every superseded decision must reach
-- a governing decision within at most one hop per decision in the corpus.
-- Depth exhaustion means a dead-end or a cycle — both are failures.
WITH RECURSIVE reach(origin, cur, hops) AS (
  SELECT key, key, 0 FROM decisions WHERE status = 'superseded'
  UNION ALL
  SELECT r.origin, s.successor, r.hops + 1
    FROM reach r
    JOIN supersessions s ON s.predecessor = r.cur
   WHERE r.hops < (SELECT COUNT(*) FROM decisions)
)
SELECT origin FROM reach
EXCEPT
SELECT r.origin FROM reach r
  JOIN decisions d ON d.key = r.cur
 WHERE d.status IN ('accepted','implemented');

-- V5. Every governing decision has at least one implementation detail
-- that is covered by at least one test criterion. Test criteria are never
-- linked directly to decisions.
SELECT d.key, d.summary
  FROM decisions d
 WHERE d.status IN ('accepted','implemented')
   AND NOT EXISTS (
       SELECT 1
         FROM decision_details dd
         JOIN detail_tests dt ON dt.detail = dd.detail
        WHERE dd.decision = d.key
   );

-- V6. Every implementation detail must belong to at least one decision.
SELECT d.key FROM implementation_details d
 WHERE NOT EXISTS (SELECT 1 FROM decision_details x WHERE x.detail = d.key);

-- V7. Withdrawn and rejected decisions keep no live links into the
-- traceability chain, and no unresolved open point stays anchored to them.
SELECT 'detail' AS link_type, x.decision, x.detail AS target
  FROM decision_details x
  JOIN decisions d ON d.key = x.decision
 WHERE d.status IN ('withdrawn','rejected')
UNION ALL
SELECT 'open-point', oxd.decision, oxd.open_point
  FROM open_points_decisions oxd
  JOIN decisions d ON d.key = oxd.decision
 WHERE d.status IN ('withdrawn','rejected')
   AND EXISTS (SELECT 1 FROM open_points op
               WHERE op.key = oxd.open_point AND op.status = 'open');

-- V8. No governing decision retains an unresolved open point.
SELECT d.key AS decision, op.key AS open_point
  FROM decisions d
  JOIN open_points_decisions oxd ON oxd.decision = d.key
  JOIN open_points op            ON op.key = oxd.open_point
 WHERE d.status IN ('accepted','implemented')
   AND op.status = 'open';

-- V9. Every open point is anchored to at least one decision.
SELECT key FROM open_points
 WHERE NOT EXISTS (SELECT 1 FROM open_points_decisions
                   WHERE open_point = key);

-- V10. Governing decisions carry recorded rationale.
-- Proposal-born: a non-empty rationale column.
-- Pre-corpus: a well-formed documents:<key>#<anchor> reference whose
-- document key exists. The renderer validates actual anchor existence.
SELECT d.key, d.rationale, d.rationale_ref
  FROM decisions d
 WHERE d.status IN ('accepted','implemented')
   AND (
     (d.origin = 'proposal'
      AND (d.rationale IS NULL OR length(trim(d.rationale)) = 0))
     OR
     (d.origin = 'pre-corpus'
      AND (
        d.rationale_ref IS NULL
        OR substr(d.rationale_ref, 1, 10) <> 'documents:'
        OR instr(d.rationale_ref, '#') <= 11
        OR instr(substr(d.rationale_ref, instr(d.rationale_ref, '#') + 1), '#') > 0
        OR substr(d.rationale_ref, instr(d.rationale_ref, '#') + 1) = ''
        OR substr(d.rationale_ref, instr(d.rationale_ref, '#') + 1)
             GLOB '*[^a-z0-9-]*'
        OR substr(d.rationale_ref, instr(d.rationale_ref, '#') + 1, 1)
             GLOB '[^a-z0-9]'
        OR substr(d.rationale_ref, 11,
                  instr(d.rationale_ref, '#') - 11) GLOB '*[^a-z0-9-]*'
        OR substr(d.rationale_ref, 11,
                  instr(d.rationale_ref, '#') - 11)
             NOT IN (SELECT key FROM documents)
      ))
   );

-- V11. A proposal renders as exactly one document of kind 'proposal',
-- and every proposal-kind document belongs to a proposal.
SELECT p.key AS proposal, d.key AS document
  FROM proposals p
  JOIN documents d ON d.key = p.document
 WHERE d.kind <> 'proposal'
UNION ALL
SELECT 'orphan-document', d.key
  FROM documents d
 WHERE d.kind = 'proposal'
   AND d.key NOT IN (SELECT document FROM proposals);

-- V12. Every test criterion is traceable indirectly to at least one
-- decision: test criterion -> implementation detail -> design decision.
-- Direct decision-to-test links do not exist in this model.
SELECT t.key
  FROM test_criteria t
 WHERE NOT EXISTS (
       SELECT 1
         FROM detail_tests dt
         JOIN decision_details dd ON dd.detail = dt.detail
        WHERE dt.test = t.key
   );

-- V13. A deferred open point is re-homed outside the decisions to which
-- it is already anchored; deferring to a source decision satisfies nothing.
SELECT op.key
  FROM open_points op
 WHERE op.status = 'deferred'
   AND EXISTS (SELECT 1 FROM open_points_decisions oxd
                WHERE oxd.open_point = op.key
                  AND oxd.decision = op.deferred_to);

-- V14. The principle replaced_by graph is acyclic.
WITH RECURSIVE walk(origin, cur, hops) AS (
  SELECT key, replaced_by, 1
    FROM principles
   WHERE replaced_by IS NOT NULL
  UNION ALL
  SELECT w.origin, p.replaced_by, w.hops + 1
    FROM walk w
    JOIN principles p ON p.key = w.cur
   WHERE p.replaced_by IS NOT NULL
     AND w.hops < (SELECT COUNT(*) FROM principles)
)
SELECT DISTINCT origin FROM walk
 WHERE hops >= (SELECT COUNT(*) FROM principles);

-- V15. The complete permitted status-transition set must be present.
-- The schema triggers reject extra/modified/deleted pairs; this catches a
-- missing seed row that would otherwise make a valid transition impossible.
WITH expected(from_status, to_status) AS (
  VALUES
    ('draft','submitted'),
    ('draft','withdrawn'),
    ('submitted','accepted'),
    ('submitted','rejected'),
    ('submitted','withdrawn'),
    ('accepted','implemented'),
    ('accepted','superseded'),
    ('implemented','superseded')
)
SELECT 'missing' AS issue, e.from_status, e.to_status
  FROM expected e
 WHERE NOT EXISTS (SELECT 1 FROM status_transitions s
                   WHERE s.from_status = e.from_status
                     AND s.to_status = e.to_status)
UNION ALL
SELECT 'unexpected', s.from_status, s.to_status
  FROM status_transitions s
 WHERE NOT EXISTS (SELECT 1 FROM expected e
                   WHERE e.from_status = s.from_status
                     AND e.to_status = s.to_status);

-- V16. Every governing decision in the canonical 'process' category has at least one
-- documentation-kind criterion through its implementation detail. If another category
-- is designated for process governance, extend this query and its fixtures.
SELECT d.key
  FROM decisions d
 WHERE d.category = 'process'
   AND d.status IN ('accepted','implemented')
   AND NOT EXISTS (
       SELECT 1
         FROM decision_details dd
         JOIN detail_tests dt ON dt.detail = dd.detail
         JOIN test_criteria t ON t.key = dt.test
        WHERE dd.decision = d.key
          AND t.kind = 'documentation'
   );

-- V17. An open point cannot carry a resolution date while still open.
-- The schema CHECK also enforces this for ordinary writes.
SELECT key FROM open_points
 WHERE status = 'open' AND resolved IS NOT NULL;
```

### Freeze baselines (`scripts/freeze_audit.sh` specification)

Freeze is a history property, so enforcement lives in the Git layer. The audit reconstructs each frozen row's content from historical commits of the `db/export/*.sql` files and diffs it against the present. Any difference outside permitted metadata transitions fails the build with a diff. **Baseline definitions, per entity — the audit's algorithm:**

| Entity                                                            | Freeze baseline commit                                                                                                                                              |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Decision (accepted, implemented, superseded, rejected, withdrawn) | The **first** commit in which the row entered any settled state. Later status transitions are metadata; they **never reset the baseline**.                          |
| Principle (current or retired)                                    | The commit that first inserted the row. Retirement is metadata; it never resets the content baseline.                                                               |
| Alternative (of a settled decision)                               | The first commit in which the owning decision entered any settled state (inherited); alternatives must already exist by then (Appendix A trigger).                  |
| Proposal document                                                 | The first commit in which the proposal's computed status became a settled, non-editable state. `empty` and `in-review` remain editable and have no freeze baseline. |

Later permitted metadata transitions do not reset baselines; an improper edit made before a transition therefore remains visible to the audit. The audit must distinguish frozen content from permitted metadata fields. For a settled decision, only the R4 status transition and the one-time `implemented` date update on `accepted → implemented` are permitted after settlement; `summary`, `category`, `origin`, `proposal`, `owner`, `created`, `keywords`, `rationale`, `rationale_ref`, `decided`, and `decided_by` are frozen. Principle `status` and `replaced_by` metadata may change only as allowed by R5; principle text and rationale are frozen.

Locating a baseline is deterministic: walk `git log` over the relevant export file, reconstruct the row at each commit by importing the files (the same import CI already runs), and identify the first commit where the trigger condition held. The audit is testable against synthetic history, including accepted→implemented, rejection, withdrawal, supersession, principle retirement, and empty proposals. For each settled decision, it must identify exactly one first-settlement baseline; no later status transition may replace it.

## Appendix C — Export pipeline (`scripts/`)

**SQL emission** (`export_design_db.sql`): emits every table in dependency order, one `.mode insert` / `.once` pair per table, rows ordered by primary key, via `sqlite3 design.db ".read scripts/export_design_db.sql"`. All data lives on the export side, seed included (R8). The exporter writes decisions with `status='draft'` and emits a separate `decision_statuses.sql` replay script as the final import step. The exporter includes every table; the statements are:

```sql
.mode insert categories
.once db/export/categories.sql
SELECT key, description FROM categories ORDER BY key;

.mode insert people
.once db/export/people.sql
SELECT handle, name, role FROM people ORDER BY handle;

.mode insert documents
.once db/export/documents.sql
SELECT key, path, title, kind, template FROM documents ORDER BY key;

.mode insert proposals
.once db/export/proposals.sql
SELECT key, title, author, created, document, milestone
  FROM proposals ORDER BY key;

.mode insert proposal_docs
.once db/export/proposal_docs.sql
SELECT proposal, doc_path FROM proposal_docs ORDER BY proposal, doc_path;

.mode insert proposal_implementation_paths
.once db/export/proposal_implementation_paths.sql
SELECT proposal, path FROM proposal_implementation_paths ORDER BY proposal, path;

.mode insert status_transitions
.once db/export/status_transitions.sql
SELECT from_status, to_status FROM status_transitions
 ORDER BY from_status, to_status;

.mode insert principles
.once db/export/principles.sql
SELECT key, principle, rationale, category, status, created, NULL AS replaced_by
  FROM principles ORDER BY key;

.mode insert decisions
.once db/export/decisions.sql
SELECT key, summary, category, 'draft' AS status, origin, proposal, owner, NULL AS decided_by,
       created, NULL AS decided, NULL AS implemented, keywords, rationale, rationale_ref
  FROM decisions ORDER BY key;

.mode insert alternatives
.once db/export/alternatives.sql
SELECT key, decision, kind, summary, rationale, created
  FROM alternatives ORDER BY key;

.mode insert open_points
.once db/export/open_points.sql
SELECT key, question, status, raised_by, created, resolved, resolution, deferred_to
  FROM open_points ORDER BY key;

.mode insert open_points_decisions
.once db/export/open_points_decisions.sql
SELECT decision, open_point FROM open_points_decisions
 ORDER BY decision, open_point;

.mode insert implementation_details
.once db/export/implementation_details.sql
SELECT key, detail, created, keywords FROM implementation_details ORDER BY key;

.mode insert test_criteria
.once db/export/test_criteria.sql
SELECT key, criterion, kind, created FROM test_criteria ORDER BY key;

.mode insert decision_details
.once db/export/decision_details.sql
SELECT decision, detail FROM decision_details ORDER BY decision, detail;

.mode insert detail_tests
.once db/export/detail_tests.sql
SELECT detail, test FROM detail_tests ORDER BY detail, test;

.mode insert supersessions
.once db/export/supersessions.sql
SELECT predecessor, successor, created
  FROM supersessions ORDER BY predecessor, successor;
```

The self-referencing `principles.replaced_by` relation is exported separately so that an arbitrary slug sort cannot make a predecessor insert before its successor. The base `principles.sql` file writes NULL in that column; this script restores every edge after all principle rows exist:

```sql
.mode list
.separator ""
.once db/export/principle_replacements.sql
SELECT printf('UPDATE principles SET replaced_by=%Q WHERE key=%Q;', replaced_by, key)
  FROM principles
 WHERE replaced_by IS NOT NULL
 ORDER BY key;
```

The status replay file is generated from the final `decisions` rows using the following SQLite CLI fragment. The fixed `seq` values impose the permitted path; `%Q` safely quotes both SQL literals, and ordering by `(key, seq)` makes output deterministic:

```sql
.mode list
.separator ""
.once db/export/decision_statuses.sql
WITH steps(key, seq, next_status, decided, decided_by, implementation_date) AS (
  SELECT key, 1, 'submitted', NULL, NULL, NULL FROM decisions
   WHERE status IN ('submitted','accepted','rejected','implemented','superseded')
  UNION ALL
  SELECT key, 1, 'withdrawn', decided, decided_by, NULL
    FROM decisions WHERE status = 'withdrawn'
  UNION ALL
  SELECT key, 2, 'accepted', decided, decided_by, NULL FROM decisions
   WHERE status IN ('accepted','implemented','superseded')
  UNION ALL
  SELECT key, 2, 'rejected', decided, decided_by, NULL FROM decisions WHERE status = 'rejected'
  UNION ALL
  SELECT key, 3, 'implemented', NULL, NULL, implemented FROM decisions
   WHERE status = 'implemented'
      OR (status = 'superseded' AND implemented IS NOT NULL)
  UNION ALL
  SELECT key, 3, 'superseded', NULL, NULL, NULL FROM decisions
   WHERE status = 'superseded' AND implemented IS NULL
  UNION ALL
  SELECT key, 4, 'superseded', NULL, NULL, NULL FROM decisions
   WHERE status = 'superseded' AND implemented IS NOT NULL
)
SELECT CASE
         WHEN next_status IN ('accepted','rejected','withdrawn') THEN
           printf('UPDATE decisions SET status=%Q, decided=%Q, decided_by=%Q WHERE key=%Q;',
                  next_status, decided, decided_by, key)
         WHEN next_status = 'implemented' THEN
           printf('UPDATE decisions SET status=%Q, implemented=%Q WHERE key=%Q;',
                  next_status, implementation_date, key)
         ELSE
           printf('UPDATE decisions SET status=%Q WHERE key=%Q;', next_status, key)
       END
  FROM steps ORDER BY key, seq;
```

The import order is normative:

1. `categories.sql`, `people.sql`, `documents.sql`, and `status_transitions.sql`.
2. `proposals.sql`, `proposal_docs.sql`, and `proposal_implementation_paths.sql`.
3. `principles.sql`, then `principle_replacements.sql`.
4. `decisions.sql` (all rows initially `draft`).
5. `alternatives.sql`, `open_points.sql`, `open_points_decisions.sql`, `implementation_details.sql`, `test_criteria.sql`, `decision_details.sql`, `detail_tests.sql`, and `supersessions.sql`.
6. `decision_statuses.sql` last.

Every foreign-key parent therefore exists before its child or relationship rows are inserted. The two generated update scripts restore self-references and final decision statuses only after their target rows exist. The import runner enables `PRAGMA foreign_keys=ON` on its connection and runs the entire sequence in one transaction; any failure rolls back the reconstruction.

The exporter's column lists are hand-maintained; CI therefore compares the emitted column shape against `PRAGMA table_info` for every table, so a schema change that misses the exporter is a build failure (R8).

**Document rendering** (`render_documents.sh`): for each `documents` row, first indexes all explicit `<!-- lale-anchor: <anchor-id> -->` markers outside fenced code blocks, rejecting duplicate IDs within a document. It then validates every non-NULL `rationale_ref` against the referenced document key and requires exactly one matching anchor marker. A missing document or anchor, malformed marker, or duplicate anchor is a build failure. For each document, it substitutes every `{{placeholder}}` **outside fenced code blocks** with its registry rendering (each backed by the closed registry below), converts `\{{` in prose to a literal `{{`, prepends the provenance stamp, and writes the result to `path`. The registry is closed and versioned with the schema; an unknown or malformed placeholder outside fences fails the build. Any committed export file or rendered document not produced by this pipeline is a build failure (R8, R9).

### Closed placeholder registry

The registry below is the complete initial set of permitted placeholders and is versioned with the schema. Proposal-scoped placeholders apply only to a proposal-kind document and use that proposal's key; using them in another document is a build failure. `{{register:<category>}}` is permitted for every key in the `categories` seed (`{{register:abi}}`, `{{register:language}}`, and so on); a category not present in `categories` is an unknown placeholder. Each rendering is emitted as a Markdown table in the listed order; the backing query or view is fixed in `db/schema.sql` or the renderer registry and is co-versioned with it.

| Placeholder               | Rendering                                                            | Backing view or fixed query                                                                                         | Ordering                          |
| ------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| `{{decisions}}`           | decisions of the current proposal                                    | `decisions` where `proposal` is the current document's proposal                                                     | `decisions.key`                   |
| `{{rationales}}`          | rationale material of the current proposal's decisions               | `decisions` rationale / `rationale_ref` for the current proposal                                                    | `decisions.key`                   |
| `{{alternatives}}`        | alternatives of the current proposal's decisions                     | `alternatives` joined through `decisions.proposal`                                                                  | `alternatives.decision, key`      |
| `{{details}}`             | implementation details linked to the current proposal's decisions    | `implementation_details` distinct via `decision_details` and `decisions.proposal`                                   | `implementation_details.key`      |
| `{{tests}}`               | test criteria linked through the current proposal's details          | `test_criteria` distinct via `detail_tests`, `implementation_details`, `decision_details`, and `decisions.proposal` | `test_criteria.key`               |
| `{{register:<category>}}` | governing decisions in one category (for example `{{register:abi}}`) | `current_decisions` filtered by `category`, where the category exists in `categories`                               | `current_decisions.category, key` |
| `{{progress}}`            | proposal progress table                                              | `proposal_progress` view                                                                                            | view order                        |
| `{{open-points}}`         | open-point dispositions linked to the current proposal's decisions   | `open_points` via `open_points_decisions` and `decisions.proposal`                                                  | `open_points.key`                 |
| `{{table:abi-layout}}`    | curated ABI type-layout rows                                         | fixed `VALUES` query declared in the renderer registry                                                              | as declared by the fixed query    |

No other placeholder name is permitted. Adding a placeholder requires adding its row here and implementing its backed query or view in the same change.

## Appendix D — Executable verification suite

The proposal is accepted only when the following fixtures run against the complete Revision 10 schema and the documented clean-import pipeline. The fixtures are executable artifacts under `scripts/tests/`; this appendix specifies their required cases, not a claim that the future repository implementation already exists. A **fixture** is a small, self-contained test setup — rows plus the assertions that must hold over them. Tests use a temporary database and assert both the expected SQL result and the expected failure mode.

### D.1 REPLACE and UPSERT guards

For each guarded table, test a duplicate insert through every uniqueness target:

- `documents`: duplicate `key` and duplicate `path`;
- `proposals`: duplicate `key` and duplicate `document`;
- `principles`, `decisions`, and `alternatives`: duplicate natural primary key.

For each case, attempt `INSERT OR REPLACE` with `PRAGMA recursive_triggers=OFF` and again with it ON. Both attempts must abort with the guard's diagnostic, and the original row must remain byte-for-byte unchanged. Attempt `INSERT ... ON CONFLICT DO UPDATE` on the same guarded tables; it must also abort before modifying the row. Then perform an explicit permitted `UPDATE` and verify it succeeds. These tests establish that the protection is database-resident and does not depend on connection pragma state. The supersession-specific REPLACE/UPSERT behavior is tested separately in D.5.

### D.2 Settled-state freeze

For each settled status (`accepted`, `implemented`, `superseded`, `rejected`, `withdrawn`), create a decision and transition it through the permitted status path. Verify that alternatives cannot be inserted, updated, or deleted after the first settled transition. Verify the same for rejected and withdrawn decisions, not only governing decisions. Verify that the freeze-audit fixture detects edits to settled decision content and that settled decisions cannot be deleted by SQL. For `draft` and `submitted`, verify the intended pre-settlement edits and deletions remain possible when restrictive child relationships (including alternatives, open-point links, and decision-detail links) have first been removed. Empty and in-review proposals must likewise remain deletable after their child rows and restrictive references have been removed. Synthetic Git-history fixtures must show that the first settled commit is the baseline and that later status transitions do not reset it.

### D.3 Rationale origin and anchors

Test that proposal-born decisions cannot set `rationale_ref` and pre-corpus decisions cannot set `rationale`. A draft may have neither; V10 must reject a governing decision without the appropriate rationale field. Test malformed references, multiple `#` separators, invalid anchor IDs, unknown document keys, missing anchor markers, duplicate anchor markers, and a valid explicit marker. Include a `doc/lale.md` template row and verify that its authored content and generated appendix coexist in the rendered export.

### D.4 Process coverage and open points

A governing decision in category `process` with a linked documentation-kind criterion must pass V16. The same decision with only acceptance/regression criteria must fail V16. A non-process governing decision is not subject to V16 but remains subject to V5. An open point with `status='open'` and a non-NULL `resolved` date must fail the schema CHECK; valid open and resolved examples must pass.

### D.5 Principle and supersession graphs

A principle replacement chain `A → B → C` must pass, with A and B retired and C current. Verify that A points to B, not directly to C. A cycle must fail V14. Verify that supersession edges reject UPDATE and DELETE, and that INSERT OR REPLACE and `ON CONFLICT DO UPDATE` cannot change an existing predecessor's successor. A supersession fixture must use decision keys whose lexicographic order is opposite their dependency order; clean import must still succeed because all decisions are inserted before supersession rows. Existing valid multi-hop chains pass; cycles and dead ends fail V4a/V4b/V4c.

### D.6 Traceability and import

Retain the V12 orphan-test-criterion fixture and V5/V6 coverage fixtures. Test a detail shared by decisions from different proposals and a test criterion shared by multiple details. Run the complete export/import round trip, status replay, principle replacement replay, foreign-key check, V1–V18, exporter shape check, and byte-identical re-export. Include negative fixtures proving that a non-NULL `implemented` date is rejected for `draft`, `submitted`, `accepted`, `rejected`, and `withdrawn`; include positive fixtures proving that an `implemented` decision and an implemented-then-superseded decision both reconstruct with their original implementation date intact.

## Appendix E — Entity-relationship diagram

Mermaid source — a plain-text notation for diagrams that GitHub renders natively — follows. Cardinalities are honest to the schema: `||--o{` means exactly one on the left, zero-or-more on the right; `|o--o{` means zero-or-one on the left (nullable FK). Composite primary keys of link tables are marked `PK,FK`. The derived views (`proposals_numbered`, `proposal_progress`, `current_decisions`) have no keys or edges of their own and are omitted.

```mermaid
erDiagram
    PEOPLE {
        TEXT handle PK
        TEXT name
        TEXT role
    }
    CATEGORIES {
        TEXT key PK
        TEXT description
    }
    DOCUMENTS {
        TEXT key PK
        TEXT path UK
        TEXT title
        TEXT kind
        TEXT template
    }
    PROPOSALS {
        TEXT key PK
        TEXT title
        TEXT author FK
        TEXT created
        TEXT document FK "UNIQUE: 1:1"
        TEXT milestone
    }
    PROPOSAL_DOCS {
        TEXT proposal PK,FK
        TEXT doc_path PK
    }
    PROPOSAL_IMPLEMENTATION_PATHS {
        TEXT proposal PK,FK
        TEXT path PK
    }
    PRINCIPLES {
        TEXT key PK
        TEXT principle
        TEXT rationale
        TEXT category FK
        TEXT status
        TEXT created
        TEXT replaced_by FK
    }
    DECISIONS {
        TEXT key PK
        TEXT summary
        TEXT category FK
        TEXT status
        TEXT origin
        TEXT proposal FK
        TEXT owner FK
        TEXT decided_by FK
        TEXT created
        TEXT decided
        TEXT implemented
        TEXT keywords
        TEXT rationale
        TEXT rationale_ref
    }
    ALTERNATIVES {
        TEXT key PK
        TEXT decision FK
        TEXT kind
        TEXT summary
        TEXT rationale
        TEXT created
    }
    OPEN_POINTS {
        TEXT key PK
        TEXT question
        TEXT status
        TEXT raised_by FK
        TEXT created
        TEXT resolved
        TEXT resolution
        TEXT deferred_to FK
    }
    OPEN_POINTS_DECISIONS {
        TEXT decision PK,FK
        TEXT open_point PK,FK
    }
    IMPLEMENTATION_DETAILS {
        TEXT key PK
        TEXT detail
        TEXT created
        TEXT keywords
    }
    TEST_CRITERIA {
        TEXT key PK
        TEXT criterion
        TEXT kind
        TEXT created
    }
    DECISION_DETAILS {
        TEXT decision PK,FK
        TEXT detail PK,FK
    }
    DETAIL_TESTS {
        TEXT detail PK,FK
        TEXT test PK,FK
    }
    SUPERSESSIONS {
        TEXT predecessor PK,FK
        TEXT successor PK,FK
        TEXT created
    }
    STATUS_TRANSITIONS {
        TEXT from_status PK
        TEXT to_status PK
    }
    PEOPLE ||--o{ PROPOSALS : authors
    PEOPLE |o--o{ DECISIONS : owns
    PEOPLE |o--o{ DECISIONS : decides
    PEOPLE |o--o{ OPEN_POINTS : raises
    CATEGORIES ||--o{ DECISIONS : classifies
    CATEGORIES |o--o{ PRINCIPLES : classifies
    PRINCIPLES |o--o{ PRINCIPLES : replaced_by

    PROPOSALS |o--|| DOCUMENTS : renders_as
    PROPOSALS ||--o{ PROPOSAL_DOCS : obliges_updates
    PROPOSALS ||--o{ PROPOSAL_IMPLEMENTATION_PATHS : changes
    PROPOSALS |o--o{ DECISIONS : groups

    DECISIONS ||--o{ ALTERNATIVES : has
    DECISIONS ||--o{ OPEN_POINTS_DECISIONS : concerns
    OPEN_POINTS ||--o{ OPEN_POINTS_DECISIONS : linked_to
    DECISIONS |o--o{ OPEN_POINTS : deferred_to

    DECISIONS ||--o{ DECISION_DETAILS : realized_by
    IMPLEMENTATION_DETAILS ||--o{ DECISION_DETAILS : realizes
    IMPLEMENTATION_DETAILS ||--o{ DETAIL_TESTS : verified_by
    TEST_CRITERIA ||--o{ DETAIL_TESTS : covers_detail
    DECISIONS ||--o{ SUPERSESSIONS : predecessor
    DECISIONS ||--o{ SUPERSESSIONS : successor
```
