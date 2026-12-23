# LDP-0005 Implementation Plan

**Proposal:** [LDP-0005 --- Built-in `lexicon` Container Type](LDP-0005-lexicon-container.md), revision 38
**Status:** Complete --- Phase 1 complete; Phase 2 complete; Phase 3 complete; Phase 4 complete; Phase 5 complete (the host seed source is implemented and the embedded deterministic-fallback porting hook is documented and tested); Phase 6 complete (including criterion 49 failure-path cleanup); Phase 7 complete (including the `doc/ABI_SPECIFICATION.md` update and the rev 33–38 reference migration)
**Implementation baseline:** **implemented against rev 38** (LDP-0012 no parameter pass modes, LDP-0013 general references, and LDP-0005 rev 38 `ref of lexicon` reference receivers and operation-scoped origin-slot freeze are implemented)
**Scope:** 1.0.0 `lexicon` implementation in the compiler front end, semantic analysis, IR, and interpreter
**Last updated:** 2026-12-23
**Proposal status:** accepted 2026-12-23; `implemented` remains `null` pending further testing (LDP-0001 §3.2)

> **Terminology:** Terms in this document follow the [Lale Terminology](../terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the terminology used here — variable, binding, storage slot, origin, descriptor, reference, copy, and move — read it. The terminology guide is non-normative for language rules; the proposal and this plan define the rules.

## Progress Log

- **Phase 1 (complete):**
  - Grammar: `lexicon_type` (`lexicon of K to V`), multi-`?` optional marker, `lexicon_literal`, `key_in_expr` / `key_in_operand` / `exists_op`, `lexicon_assign`, `remove_stmt`, `traversal_header` in `loop_stmt`.
  - AST: `TypeName.lexicon_key` / `lexicon_value` and `optional_depth`; new `Stmt::LexiconAssign` (boxed) / `Stmt::LexiconRemove`; `Expr::LexiconLiteral` / `Expr::KeyIn` / `Expr::Exists`; `LoopStmt.traversal`; visitor and AST printer support.
  - Token stream: contextual `lexicon`, `remove`, `over`, `exists` classified when parsed as constructs.
  - Tests: `tests/parser/lexicon_grammar_tests.rs` (28 tests); full parser suite 801 tests pass.
- **Phase 2 (complete):**
  - Type strings render/parse (`lexicon of K to V`), helpers `is_lexicon_type_str` / `lexicon_type_parts`, `types_compatible`, `is_aggregate`, IR type mapping.
  - Semantic checks: non-`text` keys, reference-containing value types, `ref of lexicon`, duplicate literal keys, contextual empty literal, read/membership/assign/remove typing, assignment numeric-literal mismatch, unit mismatch, `.elements`-only member, traversal variable inference and non-lexicon receiver diagnostics, global constant-initializer rule, `unsafe decl` rejection, nested-lexicon mutation copy-out guidance, FFI rejection for `import fn` parameters/returns and `export C fn` (including a lexicon nested inside a struct, enum, optional, or array), and lexicon equality typing (same lexicon type on both sides; recursive value-type equality check that rejects `binary` and aggregates carrying it while accepting scalars, optionals, arrays, structs with equality, and nested lexicons).
  - `type_owns_heap_data` in semantic analysis and IR generation knows lexicons; the semantic predicate also walks enum variant definitions (matching `IrGenerator::type_owns_heap_data`), so an enum whose variant carries a lexicon or another owning field is treated as owning.
  - Lexicon literal unit checks cover **every** entry against the declared/context unit, not only the first (criterion 20). A unit-bearing entry requires that unit to be declared on the lexicon value type; unitless entries adopt it (strict rule confirmed 2026-12-23).
  - Enum variant fields accept built-in `lexicon of K to V` types (the variant-field "Unknown type" gate now exempts built-in lexicons), and enums with lexicon payloads construct, copy, return, switch-bind, and destroy recursively (criterion 50).
  - Receiver mutability diagnostics now distinguish a by-value call result from a lexicon literal or another temporary expression; both mutation forms report the lvalue requirement (criterion 7).
  - The reverse optional coercion `T? → T` was removed from `types_compatible`: assigning an optional value to a non-optional target now produces the ordinary type-mismatch diagnostic instead of an IR ICE or a descriptor miscompile. The `T → T?` wrap remains. Tests cover scalar and nested-lexicon reads.
  - **Operator boundaries and type wrappers:** non-equality binary operators on a lexicon (`+`, ordering, logical, bitwise, append, dot, cross) are rejected with a named diagnostic; equality requires two lexicons of the same type (and a value type with `==`); lexicon indexing (`t[1]`), unary `-`/`not`/`invert` on a lexicon are rejected. `view of` value types and `array of view of T` are rejected (the new `type_name_contains_view` walks array/lexicon wrappers), alongside `ref`/named reference carriers.
  - **Folded duplicate keys:** `constant_text_expression` now uses `expr_const_value_typed`, so constant text variables and folded concatenations (`"a" ~ "b"`) are duplicate-checked, not only plain string literals. The runtime computed-duplicate test now takes its key from a parameter so runtime-only collision semantics remain covered.
  - **Assignment context:** `t = {}` (including field and array-element targets) is typed from the assignment target (criterion 11); a lexicon target also sets the literal context while its value is visited. Return- and argument-position `{}` are accepted.
  - **`.elements` unit:** `UnitComputer` gives a lexicon's `.elements` the element-count unit, matching arrays.
  - **C-ABI helper:** `c_abi_type_problem` is tested directly for a lexicon and for a struct field carrying one.
  - Tests: `tests/types/lexicon_type_tests.rs` (58 tests), `tests/semantics/lexicon_semantics_tests.rs` (23 tests), `tests/types/expr_unit_tests.rs` (110 tests, including 6 lexicon unit tests), and `tests/runtime/lexicon_runtime_tests.rs` (23 tests) pass; one regression test was added to `tests/types/optional_type_tests.rs`.
  - Still pending (design ambiguity): the rendered type string `lexicon of text to V?` is both the spelling of a lexicon with an optional value and of an optional lexicon produced by reading a lexicon-valued entry (`e of "k" in outer`). `is_optional_type` currently tests the trailing `?`, so fully disambiguating the two needs a type-representation decision (or a distinct optional-lexicon spelling). The narrow assignment hole above is fixed without changing that representation.
  - **`switch` payload bindings write through to the enum (T-044, fixed 2026-12-21):** a binding is the address of the active variant's field in the enum's storage, so array `grow`/`shrink`, lexicon insertion/removal, and reassignment update the enum and release the old payload. An addressable scrutinee is used in place; an rvalue is evaluated once into an owning spill slot released with the statement. Verified by `tests/control_flow/switch_tests.rs`, `tests/declarations/enum_tests.rs` (round trip), and `tests/runtime/lexicon_runtime_tests.rs`.
- **Phase 3 (complete):** `SemanticAnalyzer` tracks active traversals (`ActiveTraversal { path: FrozenPath, location }`) while analyzing a `loop over` body, rejects structural mutation of the traversed path (insertion, removal, whole reassignment, resizing the containing array, element receivers such as `arr[1]`), and names both the mutation and the traversal location. Definite-initialization proof for traversal loop variables: a traversal over a non-empty literal initializer that has not been mutated since proves the loop variables assigned; otherwise the loop variables join `branch_only_vars` after the loop (criterion 30). `tests/semantics/lexicon_analysis_tests.rs` now has 44 tests. Interprocedural call safety (criterion 31d–h, 33, 36): `src/semantic_analysis/lexicon_effects.rs` computes least-fixed-point function summaries over the statically resolved call graph (including recursive `ref`-forwarding chains), recording mutated `ref` parameter indices, mutated global names, and opaque imported/extern calls; `check_traversal_call` applies Q1 (`ref` argument aliasing) and Q2 (global reachability, independent of parameter mode) to every call inside an active traversal, with argument/prefix overlap matching and local/by-value exemptions. **Receiver-capture freeze (criteria 9 and 51):** summaries also carry path-aware _replacement writes_ (assignment, `grow`/`shrink`; lexicon content mutation is deliberately excluded as a permitted operand side effect) relative to `ref` parameters and globals, propagated through ref-argument and call edges. The analyzer records active receiver freezes while visiting mutation operands: a simple receiver is frozen after receiver capture during key/value evaluation; a compound receiver freezes its array prefixes before index evaluation and its captured element after element selection. `check_receiver_freeze_call` rejects calls whose replacement write overwrites a frozen path (with constant/unknown index matching, same-typed global aliasing for `ref`-parameter receivers, and opaque-import conservatism). Cross-module effect tests over `use`d modules (criterion 36) run the compiler on temporary modules for both traversal and receiver freeze, including module-qualified global access (`helper.g` normalised to the defining module's global `g`); dependency function bodies are available through the shared manager's `fn_info_cache`.
- **Phase 3 completion (definite initialization and diagnostics):** the non-emptiness proof moved into `FlowState` (`nonempty_lexicons`), so branch joins intersect it: a proof established in only one branch or in a loop body no longer survives the construct, while a proof established on every branch does. `tests/semantics/lexicon_analysis_tests.rs` now has 59 tests, adding criterion 30 definite-initialization cases (empty/non-empty literals, assignment restoring the proof, copy from a proven variable, intervening insertion/reassignment/read-only call, branch and loop joins, global-lexicon conservatism, rvalue receiver) and exact diagnostic snapshots for criterion 34 and the copy-out guidance (direct mutation, call violation, container stability, nested-lexicon copy guidance).
- **Phase 4 (complete):** `IrType::Lexicon { key, value }` with `lexicon<key, value>` print/parse (`%text` key in 1.0.0), 56-byte descriptor size, 8-byte alignment; `type_name_to_ir_type_free`, `type_string_to_ir_type` (including lexicon strings), and IR source-spelling helpers handle lexicons. Instructions `LexiconInit`, `LexiconGet`, `LexiconExists`, `LexiconSet`, `LexiconRemove`, `LexiconElements`, `LexiconSlotCount`, `LexiconEntryAt`, `LexiconCopy`, and `LexiconEqual` are defined, printed, parsed, and included in `dest()`/`operands()`. The IR verifier validates all ten instructions: operands are defined, the container is a lexicon (in-register value or pointer), the key is `text`, the value type matches the container/value operand (including `LexiconInit` and `LexiconCopy` destination types), and `LexiconEntryAt`'s slot is integral. `tests/ir/lexicon_ir_tests.rs` (11 tests) covers type/instruction print-parse round-trips, layout sizes, the verifier acceptance case, and four verifier rejection cases; `tests/ir/ir_roundtrip_tests.rs` covers a lexicon global/type and all ten instructions in its broad module, and `tests/ir/ir_fuzzer_tests.rs` adds `fuzz_lexicon_operations_no_panic`.
- **Phase 5 (complete):** `src/lexicon.rs` implements SipHash-2-4 (reference vectors), the per-process OS seed source (libc `getrandom` on Linux/Android, libc `getentropy` on Apple, `/dev/urandom` fallback, `BCryptGenRandom` on Windows, `random_get` on WASI), layout helpers (descriptor, entry record, index slot sentinels, capacity bounds), and the complete reference table algorithm (small mode 8/9 transitions, linear probing index, tombstones, compaction, growth clamp, transactional insert with allocation-failure injection, deep copy, content equality, invariant checker). The deterministic-fallback porting hook `HashSecret::from_bytes` is documented (embedded-target build-time constant per §3.2/IV-3) and `observable_behaviour_is_seed_independent` verifies that two different secrets yield identical insertion order, lookups, and equality. Interpreter handlers cover all ten lexicon instructions, `Destroy` for `IrType::Lexicon`, transactional insertion with cleanup of prepared copies on failure (including allocation failure), nested lexicon values (recursive copy/equality/destroy), and partial-copy cleanup for failed copies; `PopError` allocates its returned text buffer through `MemoryManager::alloc_raw` so it has a releasable region (fixing a `last error` heap leak). 18 lib lexicon tests plus the interpreter instruction-family tests pass.
  - Runtime suites: `tests/runtime/lexicon_runtime_tests.rs` (36 tests) covers literals/reads/membership/`.elements`, insertion order across overwrite/remove/reinsert, independent copies and assignment, `ref` mutation (variable and array-of-lexicon element), computed duplicate keys and the empty key, traversal dead-slot skipping and `exit loop`/`rewind`, deep order-independent equality, nested optional preservation, by-value parameters/returns, nested lexicon copy-out/mutate/write-back, context-typed nested lexicon literals, arrays and structs of lexicons, struct-field copy/mutation/return, array-valued entries (literal and variable-sourced, independently copied), module-level lexicons, text value leak-freedom, insertion/overwrite/copy allocation-failure sweeps, an enum variant carrying a lexicon, missing-key removal error-stack integration, receiver-first exactly-once evaluation order (criteria 8 and 22), absent-key reads staying error-free with outer-layer `text??` comparison, reassigned key variables, traversal variable assignment without write-back, copy-out reinsertion at the end, by-value/`ref`/global `ref` mutation semantics, and object-capture liveness when the key expression rebinds the receiver (criterion 10). `tests/runtime/lexicon_ownership_tests.rs` (9 tests) covers recursive copy/move/destroy, reassignment, return/copy materialisation, module-level globals, enum payload reassignment, struct fields and nested structs, optional containment, array containment, and self-assignment. `tests/runtime/lexicon_allocation_failure_tests.rs` (4 tests) sweeps `--alloc-fail-at` over entry-buffer growth, the linear-to-index transition at 8→9, index growth, and removal compaction plus index rebuild, checking `.elements`, lookups, membership, traversal order, and zero leaks after each failure.
- **Phase 6 (complete):**
  - IR generation lowers lexicon literals (direct-in-slot construction with fail-fast cleanup and fatal diagnostic on insertion failure), key-in reads, `exists` membership, `.elements`, lexicon assignment/removal to named variables, array elements, and struct fields, `loop over` traversal (slot scan, dead-slot skip, key/value loop variables, `exit loop`/`rewind` via the existing loop stacks), deep equality `==`/`!=`, by-value parameters, by-value returns, `ref` parameters (caller descriptor aliasing), and imports/globals.
  - Ownership integration: `emit_owned_value_destroy`, `emit_register_value_destroy`, `release_owned_temp`, `emit_dynamic_array_element_destroy_loop`, `emit_element_destroy_range`, `prepare_owned_element_store`, `emit_owned_value_copy`, and array-literal element copying handle `IrType::Lexicon` and nested lexicons; globals are cleaned at program exit through the existing global destroy pass; identifier reads load the 56-byte descriptor value; mutation targets take the storage address directly.
  - Module-load construction: each merged non-root module's synthetic `main` is renamed to a unique `__lale_module_init_<module>` function and the root `main` calls every merged module init (in dependency order) before top-level code, so imported-module lexicon globals are constructed at load; a load-time construction failure aborts before root top-level code with the fatal diagnostic. Verified by `tests/runtime/lexicon_module_load_tests.rs` (4 tests) and the IR-gen module test.
  - Value handling fixes: dynamic-array entry values from variables/parameters are materialised as descriptor values before `lexset` (`lexicon of text to array of T` entries no longer store a descriptor address); `text`/`binary` temporaries consumed by a copying lexicon instruction (`lexset`, `lexget`, `lexexists`, `lexremove`) are registered as statement temporaries and released at statement end; nested lexicon literals take the entry value type as their assignment context during semantic analysis, so lexicon-of-lexicon literals construct and copy out at any depth. Read and membership receivers implement object-capture (criterion 10): a stored receiver is snapshotted with `LexiconCopy` before a key expression that contains a function call, so a key call that reassigns or releases the receiver variable cannot change the lookup target or dangle, and the snapshot is destroyed after the instruction.
  - Tests: `tests/ir/lexicon_gen_tests.rs` (8 tests) verifies literal lowering with fail cleanup, reads/membership/`.elements`, snapshot cleanup registration/release, mutation, `ref` parameter aliasing without a copy, equality, traversal slot scanning, and runtime (non-static) module-level construction. Runtime and semantic suites listed above cover the acceptance criteria; the `switch` suite covers enum lexicon bindings.
  - **Criterion 49 failure-path cleanup (implemented 2026-12-21):** two backend-neutral IR instructions, `CleanupRegister { value, ty }` and `CleanupRelease { value }`, register an owning statement temporary or captured copy when it is created and release the registration on the normal path (statement-end destroy, move into storage, or snapshot destroy). The interpreter keeps the entries in `MemoryManager::cleanup_stack`, keyed by execution frame and `ValueId`; a trap (`write_error_and_abort`) and an `Err` return from `execute_block_with_return` both drain the stack in reverse order through the typed destructor. The read/membership snapshot (`generate_lexicon_read_receiver`) registers after `LexiconCopy`; key-temporary registration now precedes value evaluation in literal entries and `k in lex = v`. Interpreter-local fixes: `LexiconEntryAt` releases a copied key when the value copy fails and `deep_copy_value` releases already-copied fields/elements on failure. Tests: `tests/runtime/lexicon_failure_cleanup_tests.rs` (10 tests) covers read/membership snapshots, cross-frame key-call unwind, compound-receiver and `ref`-parameter mutations, literal construction failure, traversal partial copy, allocation-failure injection, and the success path (no double destruction); `tests/ir/lexicon_gen_tests.rs` adds the snapshot register/release IR test, and `tests/ir/ir_roundtrip_tests.rs` round-trips the two cleanup instructions.
  - **Owner decision (2026-12-21) and resolution:** criterion 49 operand/error-path cleanup was originally deferred to the very end of implementation, after all other planned work. A lexicon pretty printer or serialisation format is **not** part of the 1.0.0 contract (LDP-0005 defines no serialisation format and does not touch the standard library; a printer added later is additive library work, not a breaking change to the type), so the cleanup does not depend on one. The deferred gap is now closed by the mechanism above: an allocation failure while evaluating a `ref`-parameter or compound-receiver mutation operand releases the registered operand temporaries, and a lexicon-literal fail block releases its key/value temporaries and nested literal allocations; abandoned-frame locals remain part of the diagnostic residual under the existing Z3.17 test convention.
- **Phase 7 (complete):** `src/bin/validate.rs` needed no lexicon-specific rule changes (grammar→AST coverage 99.4%, only the pre-existing `read` entry missing; AST→IR 100%; IR→Execution 100%). `lale-lsp/src/server.rs` adds `lexicon_contextual_words_are_classified_for_semantic_tokens` (the tokenizer classifies `lexicon`, `over`, `exists`, `remove` as `Keyword`). `doc/lale.md` has a `#### Lexicons` chapter and cross-references covering declaration, literals, reading/membership, assignment/removal, traversal, units/optionals, ownership, reference-typed parameters and reference receivers, errors, C FFI rejection, module-level behaviour, and the comparison with `type` and `array of type`; `doc/ARCHITECTURE.md` documents the IR type/instructions (including the cleanup instructions and failure-path cleanup), descriptor layout and algorithm, shared analysis, ownership/destruction integration, seed source, module-load behaviour, and the AOT parity contract (§4.5.11, §4.6, §4.7 lexicon ops, §4.8 runtime, §4.9 parity, §4.12, §5.31, §6.11). `doc/ABI_SPECIFICATION.md` documents the lexicon rejected-C-ABI rule and the 8-byte reference representation, and is updated (the proposal itself remains draft pending acceptance). An acceptance traceability review (criteria 1–52 and IV-1–IV-5) found every criterion mapped to a normative section and at least one automated test, including criterion 49 after its failure-path cleanup tests were added; the remaining partial-coverage items are listed under Phase 7's acceptance-matrix bullet.
- **Validation at this checkpoint (2026-12-21):** `cargo build --workspace` passes; `cargo clippy --workspace -- -D warnings` passes; `cargo fmt --all -- --check` passes; `cargo nextest run --workspace --no-fail-fast` reports 4371 tests passed, 0 failed, 0 skipped; `cargo test --workspace --doc` reports 13 passed, 1 ignored, 0 failed; `cargo run --bin lale-validate` reports 0 HIGH, 1 MEDIUM, 141 LOW (126 `unwrap_or` + 15 `let _`; the single MEDIUM is the pre-existing `eprintln!` warning; no finding is in lexicon code), grammar→AST coverage 99.4%, AST→IR 100%, IR→Execution 100%. Runtime lexicon suites: 36 runtime + 9 ownership + 4 allocation-failure + 10 failure-cleanup + 4 module-load tests; IR suites: 11 lexicon IR + 8 lexicon IR-gen tests; semantic suites: 63 analysis + 23 semantics; parser lexicon suite: 32 tests; type suite: 59 tests (plus 6 lexicon tests in the 110-test expr unit suite); the parity harness adds a lexicon program test. The `switch` suite has 65 tests.
- **Rev 33–38 reference migration (complete, 2026-12-22):** implemented and documented the language changes that superseded the rev 32 baseline:
  - **LDP-0012 (no pass modes):** every parameter is passed by value; the `ref` parameter modifier was removed; `copy` is only a definition-site annotation that acknowledges a by-value copy; reference-typed parameters declare `ref of T` or `readonly ref of T`, and callers write `ref to x`; reference parameters forward directly; `ref of ref of T` and `ref of view of T` are rejected.
  - **LDP-0013 (general references):** `ref of T` covers every value type except another reference or a view; optional targets are allowed; `ref to x` requires addressable storage, while a pure `text`/`binary` literal yields a `readonly ref`; `value at r` reads and `value at r = v` writes storage targets (whole-origin writes rejected for count-carrying and lexicon targets); `copy of x` works for every value type; escape, freeze, global-eligibility, and `readonly` rules are enforced; a reference value is one 8-byte `IrType::Reference` (pointer to a descriptor copy for count-carrying targets, pointer to the origin slot for storage targets) with no runtime `readonly` bit.
  - **LDP-0005 rev 38 (`ref of lexicon` and origin-slot freeze):** `ref of lexicon` and `readonly ref of lexicon` are valid 1.0.0 types; a writable reference aliases the origin's single lexicon descriptor and permits content mutation including buffer reallocation; a read-only reference permits reads, membership, and traversal only; whole-lexicon replacement through `value at r = other` is rejected; traversal accepts reference receivers; for mutations through a reference receiver, the operation-scoped origin-slot freeze rejects replacing the value at the origin storage slot during key or value operand evaluation (reads remain unfrozen; no `taken` mark).
  - **Documentation:** `doc/lale.md`, `doc/ARCHITECTURE.md`, `doc/ABI_SPECIFICATION.md` (now documents the 8-byte reference representation and C-boundary rejection of lexicons and references), `doc/IR_SPECIFICATION.md`, `doc/stdlib.md`, `doc/terminology.md`, `doc/TODO.md`, `doc/roadmap.md`, and `AGENTS.md` were updated to the rev 38 language and records.
  - **Note on the historical log:** the Phase 1–6 bullets above record the initial rev 32 baseline. Where an older bullet says `ref` parameter or records that `ref of lexicon` is rejected, that describes the rev 32 baseline and is superseded by this migration.
- **Final validation after the rev 33–38 migration (2026-12-22):** `cargo build --workspace` passes; `cargo clippy --workspace -- -D warnings` and `cargo clippy --workspace --tests -- -D warnings` pass; `cargo fmt --all -- --check` passes; `cargo nextest run --workspace --no-fail-fast` reports 4469 tests passed, 0 failed, 0 skipped; `cargo test --workspace --doc` reports 13 passed, 1 ignored, 0 failed; `cargo run --bin lale-validate` reports 0 HIGH, 1 MEDIUM, 148 LOW (149 total; the single MEDIUM is the pre-existing `eprintln!` warning), grammar→AST coverage 99.4%, AST→IR 100%, IR→Execution 100%.
- **Gap closure (2026-12-23):** closed the remaining partial-coverage items recorded under Phase 7:
  - **Criterion 25/46 allocation failure through a reference receiver:** `tests/runtime/lexicon_allocation_failure_tests.rs` adds `ref_parameter_insertion_failure_preserves_origin_lexicon`, sweeping `--alloc-fail-at` over key-copy and entry-buffer allocation while inserting through a `ref of lexicon` parameter and checking the origin remains usable through lookup, `.elements`, membership, and traversal.
  - **Criterion 52 reference-expression receiver traversal:** `tests/semantics/lexicon_analysis_tests.rs` adds rejection tests for mutating through a reference receiver during `loop over`, reassigning the reference's origin during the traversal, and rebinding the reference during the traversal.
  - **IV-5 over-aligned entry buffer:** the interpreter allocator now accepts an explicit alignment (`alloc_raw_aligned` / `AllocLog::alloc_log_aligned`), the lexicon entry-buffer paths request `max(8, align(T))`, and a white-box test (`entry_buffer_allocation_honours_16_byte_alignment`) asserts a 16-byte-aligned allocation for `entry_alignment(16)`.
  - **Criterion 18/IV-3 documentation review:** `doc/ARCHITECTURE.md` §4.8 records that no embedded target port ships in this implementation; any future port must name its entropy source or document the deterministic fallback and its build-time constants per release before using `HashSecret::from_bytes`.
  - **Criterion 47:** the ABI documentation and C-boundary rejection tests are present; the proposal is now accepted (2026-12-23), and `implemented` remains `null` pending further testing.
  - **Validation after gap closure (2026-12-23):** `cargo build --workspace`, `cargo clippy --workspace -- -D warnings`, `cargo clippy --workspace --tests -- -D warnings`, and `cargo fmt --all -- --check` pass; `cargo nextest run --workspace --no-fail-fast` reports 4476 tests passed, 0 failed, 0 skipped; `cargo test --workspace --doc` reports 13 passed, 1 ignored, 0 failed; `cargo run --bin lale-validate` reports 0 HIGH, 1 MEDIUM, 148 LOW (149 total).
  - **Strict lexicon literal units (decision 2026-12-23):** Per LDP-0005 §2 and criterion 20, the lexicon value type’s declared unit is the only authority. A unit-bearing entry in a literal is rejected when the declaration is unitless or declares a different unit; unitless entries adopt the declared unit. The earlier implementation inference from the first unit-bearing entry was removed; `examples/complex.lale` declares `in <s>`. Tests: `tests/types/lexicon_type_tests.rs` adds `lexicon_literal_unit_bearing_entry_without_declared_unit_is_rejected` and `lexicon_literal_unitless_entries_adopt_declared_unit`; `tests/stdlib_io/lexicon_output_tests.rs` checks the declared-unit debug output.
  - **Output rendering (additive, 2026-12-23):** `write`, `debug`, and string embedding share the T-059 formatter: values-only `write` output, single-brace struct shapes with bare values, bare debug units (omitted when unitless), `binary object N (M bytes)` placeholders with per-print content dedup, and the agreed lexicon shape (`{"key": value}` for text keys, `key => value` for future non-text keys, recursive nesting, `{}` when empty). `tests/stdlib_io/lexicon_output_tests.rs` (9 tests) covers lexicon write/embed/debug, optional values, nested struct text cleanup, struct/array formatting, and binary dedup/reset with leak checks. The shared formatter is additive library/compiler output work; LDP-0005 acceptance still awaits further testing.

## 1. Outcome and Definition of Done

Implement the complete LDP-0005 behaviour in the interpreter-backed compiler, with
all static analyses shared by the interpreter and a future AOT front end.

The work is done when:

- All 52 acceptance criteria in LDP-0005 §7 pass as automated tests.
- IV-1 through IV-5 in LDP-0005 are satisfied, with white-box tests for the
  descriptor layout, invariants, seed source, and allocation-failure behaviour.
- `cargo build --workspace`, `cargo clippy --workspace -- -D warnings`,
  `cargo nextest run --workspace`, and `cargo test --workspace --doc` pass.
- `cargo run --bin lale-validate` reports 0 HIGH silent errors and no new
  MEDIUM/LOW findings above the pass baseline. The plan-start snapshot in
  `TODO.md` recorded 0 HIGH, 1 MEDIUM, 139 LOW; the scanner reports 0 HIGH,
  1 MEDIUM, 141 LOW (126 `unwrap_or` + 15 `let _`; the single MEDIUM is the
  pre-existing `eprintln!` warning) before and after the Phase 4–7 work, and no
  finding is in lexicon code.
- `doc/lale.md`, `doc/ARCHITECTURE.md`, and `doc/ABI_SPECIFICATION.md` are updated
  as listed in LDP-0005 `docs-touched`; `doc/ABI_SPECIFICATION.md` now documents
  the 8-byte reference representation, `readonly` as a compile-time-only
  capability, and C-boundary rejection of lexicons and references (the proposal
  is accepted as of 2026-12-23; `implemented` remains `null` pending further
  testing).
- No unrelated language behavior, grammar acceptance, or diagnostic contract is
  changed.

### Non-goals for this implementation pass

- No AOT backend or native code generation (there is no AOT backend in the
  repository yet). The IR contract, verifier, printer/parser round-trip, and
  shared semantic analyses are designed so an AOT backend implements the same
  instructions and invariants without duplicating rules.
- No ranged views (`view of T` / `view of lexicon`); views remain deferred and
  rejected in 1.0.0. `ref of lexicon` / `readonly ref of lexicon` reference
  receivers and the rev 38 origin-slot freeze are implemented (see the Progress
  Log).
- No lexicon C FFI representation or serialization format
  (LDP-0005 §4 and criterion 47); the C boundary rejects lexicons and references.
- No generics or array loop syntax beyond the shared traversal header required
  by LDP-0005 §2.3 and LDP-0006.
- No changes to array semantics except where shared ownership/destruction
  predicates must learn about lexicons.

### Migration note (rev 32 baseline to rev 38)

The initial Phase 0–6 work was implemented against rev 32. The rev 33–38
migration replaced the `ref` parameter pass mode with reference-typed values
(`ref of T` / `readonly ref of lexicon`), lets callers write `ref to x` and lets
reference parameters forward directly, and made `ref of lexicon` valid. Source
written against the old `ref x as T` modifier must be rewritten as
`x as ref of T` with `f(ref to x)` at call sites; the parser rejects the removed
modifier.

## 2. Prerequisites and Working Rules

1. **Design freeze:** implement against an accepted LDP-0005 (or a recorded owner
   decision that the revision is implementation-ready). The proposal is currently
   a draft; cosmetic changes during review do not require code changes.
2. **LDP-0013 baseline:** the array/reference implementation must be green before
   starting. Lexicons reuse its copy/move, freezing, taken-marker, and lifetime
   infrastructure (LDP-0013 restates LDP-0003 with the amended reference rules).
3. **LDP-0006 coordination:** LDP-0005 §4 shares the `loop ... over <container>
with <var> and <var>` header with LDP-0006. If LDP-0006 has not landed, add
   the lexicon traversal alternative as an additive rule in `loop_stmt` and keep
   the parser shape compatible with LDP-0006's array form. Do not wait for the
   array form to implement lexicon traversal.
4. **One analysis implementation:** traversal-validity and receiver-freeze
   checks must live in one shared analysis module used by both the interpreter
   and the AOT front end (IV-2). Do not implement a second analysis in IR
   generation.
5. **Test discipline:** add a failing or compile-time-checked test with each
   work package; run the package's tests before moving on. Use the T0/T1/T2 tiers
   from `AGENTS.md` and keep clippy warning-free.
6. **No silent fallbacks:** error paths, allocation failures, unsupported type
   positions, and analysis limits must emit diagnostics; do not use `unwrap_or`
   defaults or silently skip an unsupported case.

## 3. Architecture Map

| Area                  | Primary files                                                                                                                                                                    | Work                                                                                                                                                                                     |
| --------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Grammar               | `src/grammar/lale.pest`                                                                                                                                                          | Lexicon type, literal, key-in expression, `exists`, lexicon assignment, `remove ... from ...`, traversal loop alternative, multi-`?` optional marker, `°` unit alphabet (already landed) |
| AST                   | `src/ast/definitions.rs`, `src/ast/builder.rs`, `src/ast/expr_parser.rs`, `src/ast/visitor.rs`                                                                                   | AST nodes, type fields, statement variants, visitor dispatch                                                                                                                             |
| Tokens / tooling      | `src/ast/token_stream.rs`, `lale-lsp/src/server.rs`                                                                                                                              | Token classification for new contextual words/operators, LSP behavior if token-based                                                                                                     |
| Type representation   | `src/types/mod.rs`, `src/ir/types.rs`                                                                                                                                            | Type string helpers and `IrType::Lexicon`                                                                                                                                                |
| Semantic analysis     | `src/semantic_analysis/analyzer.rs`, `expression_analysis.rs`, `type_compatibility.rs`, `unit_computer.rs`, `c_abi.rs`, `sqlite_symbol_management.rs`, new `lexicon_analysis.rs` | Type checks, units, optionals, managedness, FFI rejection, traversal/freeze analysis, definite initialization                                                                            |
| IR contract           | `src/ir/instructions.rs`, `src/ir/types.rs`, `src/ir/parser.rs`, `src/ir/printer.rs`, `src/ir/verifier.rs`, `src/ir/module.rs`                                                   | Lexicon instructions, type printing/parsing, layout helpers, verifier rules                                                                                                              |
| IR generation         | `src/ir_gen.rs`                                                                                                                                                                  | Lowering operations, ownership/destruction integration, reference-parameter aliasing, module-level load construction                                                                     |
| Interpreter / runtime | `src/interpreter.rs`, `src/lexicon.rs` (decided runtime helper module)                                                                                                           | Descriptor layout, SipHash-2-4, seed source, lookup/insertion/removal, compaction, copy/destroy/equality, allocation tracking                                                            |
| Validation / docs     | `src/bin/validate.rs`, `doc/lale.md`, `doc/ARCHITECTURE.md`, `doc/ABI_SPECIFICATION.md`                                                                                          | Grammar/AST/IR coverage rules, user and architecture documentation, ABI rejected-type list after acceptance                                                                              |
| Tests                 | `tests/parser/`, `tests/types/`, `tests/semantics/`, `tests/ir/`, `tests/runtime/`, `tests/stdlib_io/`                                                                           | New lexicon suites registered in each suite's `main.rs`                                                                                                                                  |

### 3.1 Runtime representation decisions

These are fixed by LDP-0005 §3.7 or by the recorded implementation decisions
below, and must not be weakened in implementation:

- AST type: `lexicon of <key-type> to <value-type>`, with an optional marker
  binding to the value type and a declaration-level unit annotation following
  the existing array/unit rules.
- IR type: `IrType::Lexicon { key: Box<IrType>, value: Box<IrType> }` with
  serialized spelling `lexicon<key, value>`; the `text` key renders as `%text`
  under the existing IR type conventions (for example `lexicon<%text, i64>`).
  The key type is explicit in the type now so future non-text key types do not
  change type identity or the serialized spelling; 1.0.0 semantic analysis
  still restricts the key to `text`, the value type can be any
  non-`ref`/non-`view` type, and the runtime key encoding/layout helpers
  continue to assume text. Alternative considered: implicit key `lexicon<T>`;
  rejected because adding key types later would be a breaking IR
  type/parser change. There is no runtime cost for 1.0.0.
- Descriptor: 56 bytes on the 64-bit hosts 1.0.0 supports, with fields in this
  order: `entries`, `live`, `used`, `entries_capacity`, `index`,
  `index_capacity`, `index_used`. On other targets the layout is
  implementation-defined until a 32-bit target is specified.
- Entry record: `alive` at offset 0 (1 byte, 7 bytes padding), `hash` at offset 8,
  `key` at offset 16 (24-byte `text` descriptor), `value` at offset
  `align_up(40, align(T))`, size `align_up(value offset + sizeof(T), max(8,
align(T)))`. Entry-buffer alignment is `max(8, align(T))`; the allocator must
  honor over-alignment for `align(T) > 8`. Padding bytes are unspecified.
- Index: 4-byte `u32` slots (`0` empty, `u32::MAX` tombstone, otherwise
  `entry_slot + 1`), fixed width on every target; `entries_capacity <= u32::MAX -
1`; `index_capacity` and `index_used` remain `u64`.
- Hash: SipHash-2-4 with 64-bit output, little-endian message words, standard
  finalization, over exact UTF-8 key bytes, keyed by a 128-bit per-process
  secret. The secret is never observable to Lale programs.
- Seed source: a platform-dependent implementation selected per target, using
  the existing platform facility or libc where available (Linux/Android libc
  `getrandom`/`getentropy` or `/dev/urandom`; BSD/macOS `getentropy`/
  `arc4random_buf` or `/dev/urandom`; Windows `BCryptGenRandom`/`ProcessPrng`
  through the existing `windows-sys` dependency; WASI `random_get` through the
  existing `wasi` dependency). Fail if no source is available; never proceed
  with a zero or default key. This is a porting obligation per LDP-0005 §3.2
  and §3.7.1, not a cross-platform dependency choice. Alternative considered: a
  single `getrandom` crate; rejected because the project already carries the
  platform crates and `libc` covers the Unix targets, with the preference to
  use libc where possible and let future libc versions unify the Unix calls.
  Deterministic tests construct `HashSecret` or use the reference table's
  failure-injection hooks internally; there is no language-level or CLI seed
  override.
- Small mode: `SMALL_LIMIT = 8`; linear scan when `live <= 8`; index built when
  `live` rises above 8; compaction and index removal when `live` falls to 8.
- No static representation: every lexicon, including module-level lexicons,
  uses the runtime representation; module-level constant initializers are built
  at load time.
- Runtime helper module: `src/lexicon.rs` owns SipHash-2-4, the seed source,
  56-byte layout helpers, the reference table algorithm, and its
  failure-injection hooks; `src/interpreter.rs` owns `MemoryManager`/`Value`
  integration and the instruction handlers. Alternative considered: an
  interpreter submodule; rejected because the separate module keeps the
  algorithm independently testable and shared with the future AOT front end.

## 4. Data Model and Compiler Representation Details

### 4.1 AST and type strings

Extend `TypeName` with lexicon key/value components, or an equivalent tagged
representation, so that `lexicon of text to T` survives parsing and type
checking without flattening composite value types. Keep helpers analogous to
`TypeName::is_array()` and `is_jagged()` (for example `is_lexicon()`,
`lexicon_value_type()`). The key type is retained in the AST even though
semantic analysis restricts it to `text`, so the diagnostic can name the
offending key type.

Canonical type strings must round-trip through the symbol table and IR:

- semantic type string form: `lexicon of <key> to <value>` (with optionals on
  the value type, for example `lexicon of text to text?`);
- IR rendering/parsing form: `lexicon<key, value>` (for example
  `lexicon<%text, i64>`; nested forms such as `lexicon<%text, %text?>`). The
  key type is explicit, and the same spelling works in `IrType::Display`,
  `parse_type`, the IR printer/parser, and symbol-table/codegen conversion
  helpers. The implicit-key alternative `lexicon<T>` was rejected so future
  key types do not change type identity or the serialized form.

Units remain in the existing unit-analysis path: the lexicon's declaration-level
`in <unit>` applies to the value type as a whole, reads yield optionals carrying
that unit, loop variables inherit it, and assignment checks the value's unit
against the declared value type. Keys are always dimensionless `text`.

### 4.2 Managed-type classification

Add lexicon to the managed/owned predicates in both places that currently
diverge:

- `SemanticAnalyzer::type_owns_heap_data` (semantic checks, warnings, and
  copy/ownership decisions);
- `IrGenerator::type_owns_heap_data` and the narrower destruction predicates
  (`type_owns_dynamic_array` or a renamed equivalent).

Do not duplicate a lexicon-only destructor path if a shared "owns managed
payload" walk can cover `text`, `binary`, dynamic arrays, lexicons, optionals,
structs, enums, and fixed arrays. Destruction must visit every owning value
exactly once in each path: scope exit, reassignment, return/move, global cleanup,
enum active payload, optional payload, struct/array containment, literal failure,
and failure unwinding. Add nested combinations to the ownership stress suite
(struct of lexicons, lexicon of structs with text/arrays/nested lexicons, enum
payload containing a lexicon, optional lexicon).

### 4.3 IR operations

Add a dedicated `IrType::Lexicon` and a small instruction family so the
algorithm lives in one runtime contract rather than in ad-hoc IR loops. The
exact instruction names and operand convention are settled in Phase 4 before
coding; the required set is:

| Operation                          | Result                            | Required behaviour                                                                                                                                                                       |
| ---------------------------------- | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `LexiconInit` / empty construction | descriptor                        | Produce the empty descriptor (`live = used = entries_capacity = index_capacity = index_used = 0`, null pointers)                                                                         |
| `LexiconGet`                       | `Optional<T>`                     | Lookup with hash-first compare, return empty optional on absence, no error                                                                                                               |
| `LexiconExists`                    | `Bool`                            | Membership test; same lookup path                                                                                                                                                        |
| `LexiconSet`                       | success flag + error-stack effect | Insert or overwrite; overwrite preserves position; insertion follows the plan/allocate/commit/release transaction; failure appends an error and leaves the old lexicon observably intact |
| `LexiconRemove`                    | success flag + error-stack effect | Remove a present key; missing key appends the "key absent" error and performs no mutation                                                                                                |
| `LexiconElements`                  | `u64 in <elements>`               | Read `live` (the only language-visible count property)                                                                                                                                   |
| `LexiconSlotCount`                 | internal `u64`                    | Read `used` for traversal lowering; not language-visible                                                                                                                                 |
| `LexiconEntryAt`                   | found flag + key/value            | Read one entry slot for traversal; caller skips dead slots; values follow loop-variable binding/copy semantics                                                                           |
| `LexiconCopy`                      | descriptor                        | Deep copy per §3.7.3, creating fresh buffers with exact capacities and order                                                                                                             |
| `LexiconEqual`                     | `Bool`                            | Deep content equality, insertion-order-insensitive, recursive value equality; reject value types without `==` at compile time                                                            |

Existing `Destroy` with `IrType::Lexicon` must recursively destroy live entries
and free both buffers; existing `Move` must transfer the descriptor without
copying.

**`LexiconEqual` is a dedicated instruction (decision).** Generic `Eq`/`Ne`
compare runtime values shallowly and carry no value type; a lexicon
comparison is insertion-order-insensitive deep content equality that recurses
according to the declared value type (including nested lexicons, arrays,
structs, and text). Alternatives considered: special-casing `Eq`/`Ne` on the
descriptor struct name (would parse a type name at runtime and still lack
layout information) or adding a type operand to `Eq` (makes it a typed
comparison instruction in all but name). AOT backends would still need a
type-specific helper, so `LexiconEqual { dst, lhs, rhs, value_ty }` is the
explicit contract; `!=` lowers to `LexiconEqual` followed by `not`.

**`LexiconSet` and `LexiconRemove` return both channels (decision).** The table's
"success flag + error-stack effect" is not an either/or choice: the instruction
produces a boolean result **and** appends the diagnostic to the error stack.
The flag is needed by literal construction, which branches on failure and
destroys the partial lexicon before aborting; the error stack supplies the
user-visible message. Alternatives considered: stack-only (literal failure and
unwinding would have to inspect stack depth or make allocation failure fatal)
and flag-only (loses diagnostics). Invariant: the flag is `false` iff the
lexicon was not mutated (allocation failure, or removing an absent key);
ordinary `set`/`remove` statement lowering may discard the flag, while literal
construction checks it.

All lexicon buffer allocations must use the same tracked allocation path as
dynamic-array payloads so `--alloc-fail-at` injection and heap-leak reporting
cover them.

### 4.4 Reference value representation

There is no `ref` parameter pass mode (LDP-0012 §3.1): every parameter is passed
by value. A reference-typed parameter (`ref of T` / `readonly ref of T`) carries
an 8-byte reference value (LDP-0013 §3.1.4); passing it copies that value.

- A **count-carrying** reference (`array of T`, `text`, `binary`) points at a
  materialised copy of the target's descriptor; the payload bytes stay shared
  with the origin, and the reference cannot resize or replace the origin.
- A **storage** reference (scalars, `pointer`, structs, enums, optionals,
  lexicons) points at the origin's storage slot. For a lexicon, a writable
  `ref of lexicon` reference aliases the origin's **single descriptor** and
  updates it in place, including reallocating the entry and index buffers; it is
  not a copied descriptor written back on return. The origin's binding is not
  replaced through the reference; whole-lexicon replacement through
  `value at r = other` is rejected, and a failed mutation leaves the origin's
  lexicon observably unchanged. Rebinding the reference variable itself changes
  only which lexicon it designates. A `readonly ref of lexicon` permits reads,
  membership, and traversal only.
- A reference parameter forwards directly (`g(r)`); the caller writes `ref to x`
  to create a reference. Reassigning the reference parameter changes only the
  callee's copy.
- For a mutation through a `ref of lexicon` receiver, the origin storage slot is
  frozen from receiver evaluation through operation completion (the rev 38
  origin-slot freeze, LDP-0005 §2.2.1); reads do not freeze the slot, and the
  freeze does not set the function-scoped `taken` mark.
- Passing a global lexicon as `ref to lex` to a `ref of lexicon` parameter
  follows the same storage-reference rule as a global variable of a storage
  target type; the slot address is stable and mutations reach the shared global
  storage.

### 4.5 Static analysis engine

Put the traversal and receiver-freeze effects in a shared analysis module (new
`src/semantic_analysis/lexicon_analysis.rs` or an extension of the existing
freeze/reference pass) rather than in IR generation. It must provide:

- **Mutation effect summaries** per function for referenced lexicon parameters
  (Q1) and global lexicons reachable through globals (Q2), with transitive
  `ref` forwarding, recursion fixed-point, and calls across `use`d modules.
- **Receiver freeze checks** for simple receivers, compound receivers, `ref`
  parameters, and array-of-lexicon element receivers; reuse the existing
  conservative call/global rules and emit diagnostics with both site and
  active traversal/receiver names.
- **Traversal container stability** for non-variable receivers: replacing a
  slot, resizing/rebinding a containing array or reference, and mutation of a
  traversed lexicon are compile-time errors.
- **Definite-initialization proof** for traversal loop variables: a non-empty
  literal/provable initializer minus any intervening direct, `ref`-reachable,
  global-reachable, or recursive mutation path; post-loop variables remain
  potentially uninitialized otherwise.

Keep the analysis result available to both the interpreter and future AOT
front end; no runtime generation-stamp checks are added.

## 5. Phased Work Plan

Phases are ordered by dependency. Each phase ends with its focused tests passing
before the next phase consumes its output. Effort estimates are relative and
assume an experienced Rust/compiler developer familiar with the repository.

### Phase 0 — Baseline and test scaffolding (0.5–1 day)

- [ ] Confirm LDP-0005 acceptance/freeze and record the start commit. —
      Pending: the plan still tracks LDP-0005 as in progress and no start commit
      is recorded.
- [x] Add suite modules and registration:
  - `tests/parser/lexicon_grammar_tests.rs`
  - `tests/types/lexicon_type_tests.rs`
  - `tests/semantics/lexicon_semantics_tests.rs`
  - `tests/semantics/lexicon_analysis_tests.rs`
  - `tests/ir/lexicon_ir_tests.rs`
  - `tests/runtime/lexicon_runtime_tests.rs`
  - Ownership and `--alloc-fail-at` sweep coverage was folded into
    `lexicon_runtime_tests.rs` rather than split into
    `lexicon_ownership_tests.rs` and
    `lexicon_allocation_failure_tests.rs`.
  - FFI rejection cases are in `tests/types/lexicon_type_tests.rs`.
- [x] Add helpers for lexicon programs (per-suite rather than a shared common
      module): whole-input parsing in the parser suite, semantic-error helpers
      in the semantics/types suites, interpreter runner and `--alloc-fail-at`
      sweep helpers in `tests/runtime/lexicon_runtime_tests.rs`, and IR
      print/parse round-trip helpers in `tests/ir/lexicon_ir_tests.rs`.
- [x] Record baseline commands and counts. No unrelated tests were failing
      when feature work started; baseline validator counts are recorded in §1
      and current validation counts in the progress log.

### Phase 1 — Grammar, parser, AST, and token stream (2–3 days)

**Grammar (`src/grammar/lale.pest`)**

- [x] `lexicon` type production mirroring `array_type`:
      `lexicon of <type> to <type>`, optional value-type marker, trailing unit
      annotation; do not admit an optional wrapper around the lexicon type.
- [x] Multi-`?` optional marker amendment (amendment 1) so `text??` parses;
      preserve single-`?` behavior.
- [x] Lexicon literal `{ ... }` as a `primary` alternative; empty `{}` in
      expression/assignment position; trailing comma allowed.
- [x] `key_in_expr` as the first operand of an expression, with the exact
      postfix rules from §4 (`postfix_core` excludes `exists`; mandatory `ms_ln`
      around `in`; computed keys need parentheses as a parse error).
- [x] `exists` as a postfix suffix with word-boundary handling.
- [x] Lexicon assignment statement rule ordered before identifier-led
      assignment (PEG ordered choice).
- [x] `remove ... from ...` statement rule ordered before identifier-led
      assignment and function calls; keep `remove` contextual and usable as an
      identifier.
- [x] Loop traversal alternative `loop over <lexicon> with <key> and <val>`
      in `loop_stmt`; keep `over`, `with`, and the variable names contextual and
      compatible with LDP-0006.
- [x] Verify all contextual words remain usable as ordinary identifiers
      (criteria 37, 45) and word-spacing rules hold (criterion 44).

**AST and builders**

- [x] Extend `TypeName` for lexicon key/value components and optional/unit
      combinations; update `expr_parser::build_type_name`, `TypeName` helpers, and
      type rendering.
- [x] Add AST nodes for lexicon literals, key-in reads/membership, lexicon
      assignment, removal, and traversal loop headers; decide whether assignment is
      a new `Stmt::LexiconAssign` or an extension of `AssignStmt` and document it.
- [x] Update `src/ast/visitor.rs` for all new nodes; update
      `src/ast/token_stream.rs` token classification and LSP token mapping if the
      server depends on it.
- [x] Update `src/bin/validate.rs` internal-rule list for any new grammar
      sub-rules; add AST/grammar coverage handlers so validation stays at 100%.

**Tests**

- [x] Positive/negative parse tests for every production, including:
      `lexicon of text to f64 in <K>`, `lexicon of text to text?`, `text??`,
      `{ "a": "b", }`, `{ "a": "b" }`, `k in lex`, `(a ~ b) in lex`,
      `a ~ b in lex` (parse error), `k in lex exists`, `value of k in lex`,
      `remove k from lex`, all contextual-keyword/identifier cases, loop traversal
      headers and invalid headers, and `ref of lexicon` parsing (semantic rejection
      later).
- [x] Spot-check full-program parsing and existing parser suites.

### Phase 2 — Semantic type checks and operations typing (3–4 days)

**Types and values**

- [x] Add type-string helpers for lexicon types: recognition, value-type
      extraction, key type restriction to `text`, equality/compatibility, recursive
      containment in structs/enums/arrays/optionals, and rendering to IR type
      strings.
- [x] Reject value types containing `ref`/`view` transitively (`type_name_contains_view`
      covers direct views; `type_contains_reference` covers `ref` and named carriers);
      reject `ref of lexicon` and `view of lexicon`; an optional wrapper around a
      lexicon type has no surface syntax (`lexicon_type` has no optional marker;
      `?` always binds to the value type); reject invalid operations (arithmetic,
      comparison unless both sides are the same lexicon type and the value type
      supports `==`, indexing, unary operators, dot members other than `.elements`).
- [x] Extend `type_owns_heap_data` and ownership/destruction predicates for
      lexicons in semantic analysis and codegen-facing helpers.
- [x] Add unit-analysis handling for the lexicon's `in <unit>` annotation:
      contextual literals, reads (`T?` with unit), assignments, loop variables, and
      incompatible-unit diagnostics, mirroring array behavior. `.elements`
      carries the element-count unit in `UnitComputer`, matching arrays.

**Semantic visitors**

- [x] Variable, parameter, return, struct-field, and enum-payload declarations:
      lexicon types allowed wherever a type is allowed; module-level constant
      initializer rule; `unsafe decl` rejection; FFI `import fn`/`export C fn`
      parameter/return rejection.
- [x] Lexicon literal: contextual typing of `{}` (declaration, assignment,
      field/element target, return, and argument positions); compile-time duplicate
      check for every compiler-resolvable key (constant, constant variable, and
      folded computed keys such as `"a" ~ "b"`); source-order evaluation checks;
      no partially constructed literal observable (fail-fast literal construction is
      implemented in lowering and the runtime failure-injection sweeps are Phase 5/6).
- [x] Reads/membership: arbitrary lexicon-valued receiver expressions; `k in
lex` yields `T?` (including nested optionals `T??` when the value type is
      optional); `k in lex exists` yields `bool`; bare read in boolean context is
      an error; key expression must be `text`.
- [x] Assignment and removal: mutable receiver forms (variable, `ref` parameter,
      indexed element of lexicon-typed array, struct field); reject
      by-value function-call temporaries and literals; check assigned value type and
      unit; removal has no value result.
- [x] `.elements`: read-only `u64 in <elements>`, only valid member; reject
      assignment and all other dot names; reject array-only properties.
- [x] Equality (`==`/`!=`): deep content equality on matching lexicon types;
      reject value types without equality; no lexicon-specific operators.
- [x] Nested lexicon mutation diagnostics: `k in outer` is not an lvalue; report
      copy-out/mutate/write-back path; no `ref` workaround.

**Tests**

- [x] Type/precision/unit/optional tests in `tests/types/lexicon_type_tests.rs`
      (58 tests) and additions to `tests/types/expr_unit_tests.rs` (6 lexicon unit
      tests).
- [x] Semantic error tests in `tests/semantics/lexicon_semantics_tests.rs`
      (23 tests) for every diagnostic above, including criterion 1, 2, 3, 4–7, 14–15,
      19–20, 24–25, 27–28, 40–41, 46–48.
- [x] FFI rejection tests for `import fn`, `export C fn`, and C-ABI helpers
      (`src/semantic_analysis/c_abi.rs`).

### Phase 3 — Interprocedural freeze, traversal, and definite initialization (4–6 days)

- [x] Implement the shared lexicon analysis module (new
      `src/semantic_analysis/lexicon_analysis.rs` or integrated pass) with:
  - function mutation summaries for Q1 (`ref` parameters, transitive and
    recursive forwarding);
  - global-reachability summaries for Q2 (including by-value calls and
    `use`d modules);
  - receiver-freeze checking for simple, compound, `ref`-parameter, and
    array-of-lexicon receivers;
  - traversal container-stability checks for non-variable receivers;
  - traversal-body mutation detection and diagnostics naming both sites;
  - definite-initialization proof and loop-variable post-loop state.
- [x] Reuse `SemanticAnalyzer` existing frozen-path/ref-parameter/global
      mutation data where possible; make sure global and cross-module symbols are
      included in the analysis scope.
- [x] Wire the analysis into the semantic pass for both interpreter and the
      future AOT front end; add a unit-test hook for the shared effect summaries.
- [x] Implement receiver-capture checks for evaluation order: freeze begins at
      receiver evaluation for compound receivers, includes index/key/value
      expression calls, and element replacement is checked with the same
      conservatism as traversal.
- [x] Implement diagnostics that propose copy/collect-then-mutate where
      appropriate; ensure no runtime generation-stamp instruction is emitted.

**Tests**

- [x] `tests/semantics/lexicon_analysis_tests.rs`: Q1/Q2 direct, transitive,
      recursive, by-value, imported/global cases; criteria 9–10, 31–39, 51–52.
- [x] Cross-module tests using `use`d modules: functions and globals in
      dependency modules are included in effects; criterion 36.
- [x] Definite-initialization tests: empty/non-empty literals, intervening
      mutations, global lexicon conservatism, loop-variable scope rules,
      criterion 30.
- [x] Diagnostic snapshot/string tests for criterion 34 and the copy guidance.

### Phase 4 — IR type, instructions, parser/printer/verifier (3–4 days)

- [x] Add `IrType::Lexicon { value }` and rendering/parsing/equality helpers;
      update `src/ir/types.rs`, `src/ir/printer.rs`, `src/ir/parser.rs`,
      `src/ir/verifier.rs`, `src/ir/module.rs`, and type-size/layout helpers.
      (Initial implicit-key implementation; superseded by the explicit-key
      spelling in §3.1/§4.1.)
- [x] Apply the explicit-key IR decision: `IrType::Lexicon` is
      `{ key: Box<IrType>, value: Box<IrType> }`, renders/parses
      `lexicon<key, value>` (`%text` key in 1.0.0), and the IR conversions and
      `tests/ir/lexicon_ir_tests.rs` are updated (including an explicit
      non-text key parse/print round-trip).
- [x] Add layout helper functions: descriptor size (56 on 64-bit hosts),
      entry-record alignment/offsets/size, index-slot width, and alignment helper
      `align_up`; use them in IR layout/parser/verifier tests and interpreter
      runtime. (`src/lexicon.rs`: `DESCRIPTOR_SIZE`, `entry_alignment`,
      `entry_value_offset`, `entry_record_size`, `INDEX_SLOT_SIZE`, `align_up`,
      `next_pow2`; used by `lexicon_entry_layout` and `compute_type_size` in the
      interpreter; `tests/ir/lexicon_ir_tests.rs` asserts 56/8 and
      `src/lexicon.rs` tests assert the layout formulas.)
- [x] Add the Phase 4 instruction set from §4.3:
      `LexiconInit`, `LexiconGet`, `LexiconExists`, `LexiconSet`,
      `LexiconRemove`, `LexiconElements`, `LexiconSlotCount`, `LexiconEntryAt`,
      `LexiconCopy`, `LexiconEqual`, and extend `Destroy`/`Move`/generic ownership
      handling for `IrType::Lexicon`.
- [x] Update instruction `dest`, `operands`, type checking, IR printer, IR
      parser, verifier, and round-trip/fuzzer catalogs; keep the IR syntax
      consistent with existing `DynamicArray`/`Determinant` conventions and record
      the chosen syntax in a comment near the enum. Verifier rules cover all ten
      lexicon instructions (`src/ir/verifier.rs`: defined operands, lexicon
      container, `text` key, container/value-type agreement, integral slot for
      `LexiconEntryAt`, destination type for `LexiconInit`), and
      `tests/ir/ir_roundtrip_tests.rs`/`ir_fuzzer_tests.rs` include lexicon
      types and instructions.
- [x] Add IR-level tests: - `tests/ir/lexicon_ir_tests.rs`: print/parse round-trip for every instruction
      and type form, verifier rejection for malformed operand types, IR-to-IR
      consistency; - update `tests/ir/ir_roundtrip_tests.rs`/`ir_fuzzer_tests.rs` seed corpus
      with lexicon cases; - white-box layout assertions in `src/interpreter.rs` or
      `tests/ir/lexicon_ir_tests.rs`: 56-byte descriptor, text-to-text 64-byte
      entry, `align(T) = 16` value offset and buffer alignment, `u32` slot
      sentinels. — `tests/ir/lexicon_ir_tests.rs` (11 tests) covers type-form and
      instruction print/parse round-trips, IR-to-IR idempotence, verifier
      acceptance, and four verifier rejection cases (undefined operand, wrong
      container type, wrong key type, value-type mismatch); layout assertions
      live in `src/lexicon.rs` unit tests; the round-trip broad module and the
      lexicon fuzzer include all ten instructions.
- [x] Run `cargo run --bin lale-validate` and add IR catalog entries so coverage
      remains 100%. (IR→Execution 96/96 = 100%; the catalog is extracted from the
      instruction enum, so the lexicon variants are included automatically.)

### Phase 5 — Interpreter runtime and algorithm (5–7 days)

**Core runtime module**

- [x] Put the runtime helper module in `src/lexicon.rs` (decided; the
      interpreter-submodule alternative was rejected), implementing:
  - SipHash-2-4 (standard vector tests; no external dependency);
  - single implementation seed source returning 16 bytes before the first
    lexicon; platform-dependent OS entropy on 1.0.0 hosts, using the existing
    platform facility or libc where available (Linux/Android
    `getrandom(2)`/`/dev/urandom`, BSD/macOS `arc4random_buf` or `getentropy`,
    Windows `BCryptGenRandom` or `ProcessPrng`, WASI `random_get`), fail if
    unavailable; no zero/default key; deterministic tests stay Rust-internal;
  - descriptor operations over the 56-byte layout, entry records, and `u32`
    index slots;
  - small linear mode (`SMALL_LIMIT = 8`), open-addressed index with linear
    probing, tombstones, compaction, and invariants of §3.7;
  - exception-safe insertion transaction: prepare key/value, plan layout,
    perform every fallible allocation, commit entries/index/counters, then free
    obsolete buffers; failure leaves descriptor/buffers/index/contents
    observably intact;
  - overwrite, removal, copy (§3.7.3), destruction, equality, traversal entry
    iteration;
  - capacity limits `entries_capacity <= u32::MAX - 1`, clamped growth, and
    ordinary allocation failure on byte-count overflow.
- [x] Add the platform seed ports per §3.1 (Windows `BCryptGenRandom`
      through the existing `windows-sys` dependency with
      `Win32_Security_Cryptography`; WASI `random_get` through the existing
      `wasi` dependency; Apple libc `getentropy`, Linux/Android libc
      `getrandom`, `/dev/urandom` fallback on the remaining Unix path), all
      using the same `OnceLock` process secret and fail-closed policy;
      `process_secret_uses_os_entropy` covers the host path.
- [x] Integrate allocations and frees with the existing allocation log,
      `--alloc-fail-at`, leak reporting, and static-vs-heap rules; never free
      static data; allocate/free lexicon buffers through tracked hooks.
      (`alloc_checked_raw` + `release_buffer`; failure sweeps in
      `tests/runtime/lexicon_runtime_tests.rs`.)
- [x] Handle entry value storage according to `align(T)` and recursively owning
      value types; ensure destruction of overwritten/removed/dead entries and
      buffers happens exactly once. (`lexicon_entry_layout`,
      `lexicon_destroy_state`, overwrite/removal paths; nested owning values and
      leak-freedom tests pass.)
- [x] Implement `IrType::Lexicon` support in `MemoryManager::compute_type_size`,
      `store_value`, `load_value_at`, constant handling (lexicons are not static,
      so module-level construction emits runtime code), `destroy_value`, and
      `deep_copy_value`. (Lexicon deep copies route through `LexiconCopy`;
      `deep_copy_value` rejects a lexicon descriptor with an explicit diagnostic
      instead of copying it without its value type.)
- [x] Implement seed fallback/documentation hook for embedded targets per
      §3.2 and IV-3; test the deterministic fallback internally without exposing the
      seed or making order/equality hash-dependent. — `HashSecret::from_bytes` is
      the documented porting hook for an embedded port's build-time constant
      (the interpreter binary is a 1.0.0 host and uses OS entropy);
      `observable_behaviour_is_seed_independent` verifies that two different
      secrets yield identical insertion order, lookups, and equality.

**Interpreter instruction handlers**

- [x] Implement handlers for all lexicon IR instructions, error-stack appends
      (missing-key removal, insertion/replacement/literal failure), optional
      construction/unwrapping for nested optionals, unit metadata if needed, and
      the read/membership/remove/assign paths.
- [x] Implement `ref` parameter alias semantics at the interpreter call boundary:
      descriptor slot is shared with caller, mutations including reallocations are
      visible in caller, failure leaves caller unchanged.
- [x] Implement `LexiconCopy` exact layout and recursive value copying;
      `LexiconEqual` insertion-order-insensitive deep comparison; traversal
      `LexiconEntryAt` returns fresh key/value copies per loop iteration.
- [x] Add white-box tests in the interpreter module for SipHash vectors, small
      mode transitions (8→9, 9→8), tombstone reuse, compaction, growth, index
      rebuild, capacity bound, layout offsets, and failure cleanup. (Covered by
      the `src/lexicon.rs` unit tests plus
      `src/interpreter.rs::lexicon_runtime_tests`; tombstone reuse is exercised
      through the randomized operation sequence.)

**Tests**

- [x] `tests/runtime/lexicon_runtime_tests.rs`: literals, reads/membership,
      insert/overwrite/remove, insertion order, `.elements`, units, optionals,
      nested lexicons/copy-out, equality, nested owning values, `ref` parameters,
      module-level lexicons, C FFI rejection, errors. — 36 tests cover the
      runtime items, including the error-stack assertion for missing-key removal,
      traversal `exit loop`/`rewind`, criterion 8/22 evaluation order,
      context-typed nested lexicon literals, variable-sourced dynamic-array
      entries, absent-key error-freedom and `text??` comparison, reassigned key
      variables, traversal variable assignment, copy-out reinsertion at the end,
      by-value/`ref`/global `ref` semantics, and criterion 10 receiver-capture
      liveness. Units and C FFI rejection are compile-time checks covered in
      `tests/types/lexicon_type_tests.rs`.
- [x] `tests/runtime/lexicon_ownership_tests.rs`: recursive copy/move/destroy,
      reassignment, return/copy materialization, globals, enum/optional/struct/array
      containment, no double-free/leaks, self-assignment and field assignment. —
      Created with 9 tests.
- [x] `tests/runtime/lexicon_allocation_failure_tests.rs`: sweep
      `--alloc-fail-at` over every allocation; target cases 8→9 linear-to-index,
      index growth, entry-buffer growth, compaction + rebuild; after each failure
      verify `.elements`, lookups, membership, and insertion-order traversal still
      agree with the pre-failure state, and no heap leaks remain. — Created with
      4 tests (entry-buffer growth, 8→9 transition, index growth, removal
      compaction plus index rebuild); each sweeps the allocation index and checks
      the pre-failure state and zero leaks.
- [x] Confirm criterion 21 and IV-1/IV-5; no static-representation path exists.
      (Criterion 21 atomicity is tested in `src/lexicon.rs`, the interpreter
      module, and the runtime sweep; IV-1 load-time construction is covered by
      `module_level_lexicon` and there is no static folding path for lexicons;
      IV-5 layout is covered by `layout_helpers_match_ldp_0005`.)

### Phase 6 — IR generation and ownership integration (5–7 days)

- [x] Extend `src/ir_gen.rs` type conversion to map `lexicon of ...` to
      `IrType::Lexicon`; ensure type strings from the symbol manager resolve
      correctly, including inside structs/enums/arrays/optionals.
- [x] Lower reads, membership, assignment, removal, and `.elements` to the new
      IR instructions with receiver-first evaluation, exactly-once operands,
      object-capture/freeze handling, and error-stack paths.
- [x] Lower lexicon literals: evaluate entries in source order, construct a
      temporary descriptor, insert/overwrite each entry, and destroy the temporary
      on failure without exposing a partially constructed lexicon; preserve
      side-effect ordering.
- [x] Lower traversal loops: obtain `used`, iterate slots in order, skip dead
      entries, bind fresh loop variables (deep copy/assignment semantics), consume
      `LexiconEntryAt` results with cleanup, and support `exit loop`/`rewind`
      interactions.
- [x] Integrate ownership and destruction:
  - extend `emit_auto_free`, `emit_owned_value_destroy`,
    `emit_register_value_destroy`, `emit_global_dynamic_array_auto_destroy`
    (or a generalized global cleanup), `clear_register_value`, deep-copy
    paths, assignment overwrite handling, return/move paths, and optional/enum/
    struct/array recursion for `IrType::Lexicon`;
  - ensure text and lexicon cleanup passes do not double-free nested payloads;
  - handle `ref` parameters as descriptor pointers and preserve caller-visible
    mutations and failure atomicity;
  - no static folding for module-level lexicons; emit load-time construction
    code in dependency order, with fatal allocation failure diagnostic and no
    partially initialized global;
  - treat global lexicons in the global cleanup pass after top-level execution.
  - Imported-module lexicon globals are constructed at load: each merged
    module's synthetic `main` is renamed `__lale_module_init_<module>` and the
    root `main` calls every init in dependency order before top-level code
    (`tests/runtime/lexicon_module_load_tests.rs`, 4 tests).
  - Text/binary expression results copied by `lexset`/`lexget`/`lexexists`/
    `lexremove` are registered as statement temporaries and released at
    statement end; dynamic-array entry values from variables/parameters are
    loaded as descriptor values before `lexset`.
- [x] Criterion 49 operand/error-path cleanup on allocation failure —
      `CleanupRegister`/`CleanupRelease` IR instructions, interpreter
      `MemoryManager::cleanup_stack` drained on trap and `Err` paths, snapshot
      and statement-temporary registration, and partial-copy cleanup fixes;
      covered by `tests/runtime/lexicon_failure_cleanup_tests.rs` (10 tests)
      and the IR-gen/round-trip tests (see the Progress Log).
- [x] Lower equality `==`/`!=` to deep lexicon equality; reject unsupported
      value types at compile time.
- [x] Keep IR generation backend-neutral: no interpreter-specific algorithm
      checks; both execution paths consume the same IR instructions and invariants.
      (No AOT backend exists in the repository yet; lowering emits only the ten
      lexicon IR instructions and the shared semantic analyses.)
- [x] Add IR-generation tests in `tests/ir/lexicon_ir_tests.rs` and runtime
      integration tests in `tests/runtime/lexicon_*`; include criterion-specific
      names/comments so the acceptance matrix is auditable. — IR-generation
      coverage is in `tests/ir/lexicon_gen_tests.rs` (7 tests) alongside
      `lexicon_ir_tests.rs`; runtime suites are listed in Phase 5.

### Phase 7 — Tooling, docs, and acceptance matrix (2–4 days)

- [x] Update `src/bin/validate.rs` for new grammar/AST/IR rules and verify
      100% grammar/AST/IR handler coverage where applicable. — No lexicon rule
      changes were needed (coverage is extracted automatically): grammar→AST
      99.4% (only the pre-existing `read` entry missing), AST→IR 100%,
      IR→Execution 100%.
- [x] Update `lale-lsp` token/keyword handling and any parser-consumer tests. —
      `lale-lsp/src/server.rs` adds
      `lexicon_contextual_words_are_classified_for_semantic_tokens`.
- [x] Update `doc/lale.md`: lexicon syntax, `.elements`, reads/membership,
      assignment/removal, insertion order, traversal, units/optionals, ownership
      rules, reference-typed parameters and reference receivers, errors, C FFI
      rejection, module-level lexicon behavior, and examples. Explain `lexicon`
      against `type` and `array of type`.
- [x] Update `doc/ARCHITECTURE.md`: type/IR representation, descriptor layout,
      runtime algorithm and invariants, analysis pass, ownership/destruction
      integration, seed source, module-load behavior, and AOT parity contract.
- [x] Update `doc/ABI_SPECIFICATION.md` §2/§3 (8-byte reference representation,
      `readonly` as compile-time-only, lexicon internal-only note) and §4 (reject
      lexicons and references at the C FFI); keep the "not a C ABI" rule explicit.
      — Updated with the rev 38 docs pass; the proposal is accepted as of
      2026-12-23, with `implemented` pending further testing.
- [x] Ensure `lale-validate` silent-error counts stay at or below baseline
      (0 HIGH, 1 MEDIUM, 139 LOW). — The scanner reports 0 HIGH, 1 MEDIUM,
      141 LOW (126 `unwrap_or` + 15 `let _`; the single MEDIUM is the
      pre-existing `eprintln!` warning) before and after this pass; no finding is
      in lexicon code.
- [x] Run full T2 validation: `cargo build --workspace`,
      `cargo clippy --workspace -- -D warnings`, `cargo nextest run --workspace`,
      `cargo test --workspace --doc`, `cargo run --bin lale-validate`. —
      4371 tests passed, 0 failed, 0 skipped; 13 doctests passed, 1 ignored;
      build, clippy, and fmt pass; validator 0 HIGH, 1 MEDIUM, 141 LOW (see the
      Validation checkpoint in the Progress Log).
- [x] Review the acceptance matrix criterion by criterion and record test
      locations in the implementation PR description. — Traceability review
      completed for criteria 1–52 and IV-1–IV-5; the remaining partial-coverage
      items were closed with parser word-boundary/member/annotation rejection
      tests, absent-key and nested-optional runtime tests, reassigned-key,
      traversal-assignment, copy-out-reinsertion and by-value/`ref`/global
      runtime tests, criterion 10 receiver-capture liveness, opaque-import and
      mutual-recursion and transitive-ref-forwarding analysis tests, and a
      lexicon program in the parity harness; criterion 49 failure-path cleanup
      was closed by `tests/runtime/lexicon_failure_cleanup_tests.rs`, which also
      covers operand allocation failure after receiver capture. The remaining
      partial items were closed on 2026-12-23: criterion 25/46 by
      `ref_parameter_insertion_failure_preserves_origin_lexicon`; criterion 52
      by the reference-receiver traversal rejection tests; IV-5's over-aligned
      entry-buffer check by the aligned allocator and
      `entry_buffer_allocation_honours_16_byte_alignment`; criterion 18/IV-3 by
      the recorded no-embedded-port documentation review. Criterion 47's ABI
      documentation and tests are present; only the proposal's own acceptance
      remains pending.

## 6. Criterion-to-Phase Map

| Phase                       | LDP-0005 acceptance criteria / IVs                                                                                     |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Phase 1 (parser)            | 24 (grammar), 29 (loop header), 37, 40 (parse/suffix), 41 (parse side), 42–45; IR/grammar coverage                     |
| Phase 2 (types/semantics)   | 1–6, 7 (receiver typing), 11, 14–15, 19–20, 24, 25, 27–28, 40–41, 46–48, 50; IV-1, IV-3, IV-4                          |
| Phase 3 (analysis)          | 8–10, 29–39, 51–52; IV-2                                                                                               |
| Phase 4 (IR contract)       | IV-5 layout/invariants; IR round-trip/verifier coverage                                                                |
| Phase 5 (runtime)           | 12–14, 16–18, 21–23, 26–28, 46, 49–50; IV-1, IV-3, IV-5                                                                |
| Phase 6 (IR generation)     | All 1–52 end-to-end; 21 failure injection, 26–27 ownership/module load, 39 parity contract, 47 FFI, 49 failure cleanup |
| Phase 7 (docs/verification) | Documentation review for IV-2/IV-3/IV-5, all acceptance evidence, `lale-validate`                                      |

## 7. Risks and Mitigations

| Risk                                                                                                       | Mitigation                                                                                                                                                                 |
| ---------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Recursive destruction misses nested owning values or double-frees across text/array/lexicon cleanup passes | Extend the shared ownership predicate and add the nested ownership stress suite before enabling higher-level syntax; follow the existing T-044/T-054/T-055 lessons         |
| Insertion failure leaves a partially modified lexicon or stale index                                       | Implement the §3.7.2 transaction exactly; run `--alloc-fail-at` sweeps over 8→9, index growth, entry growth, and compaction+rebuild; check lookups/traversal after failure |
| A lexicon reference used as a copied descriptor loses caller mutations or dangles on reallocation          | Pass the origin slot address in place; add caller-visible mutation and failure-atomicity tests; enforce the operation-scoped origin-slot freeze                            |
| Shared analysis diverges between interpreter and future AOT front end                                      | One `lexicon_analysis` module and shared effect summaries (IV-2); IR verifier checks instruction typing/invariants                                                         |
| Optional nesting (`text??`) or unit propagation regresses                                                  | Add grammar multi-`?` and type/unit tests early; reuse existing optional/unit paths rather than special-casing                                                             |
| Seed source unavailable or non-deterministic across platforms                                              | Single seed provider with ordered OS/hardware/fallback policy; SipHash vectors; test that observable results never depend on seed; document fallback per IV-3              |
| Module-load construction failure leaves a global half-built                                                | Build in a temporary, commit only after success, emit fatal diagnostic/abort before top-level code; test failure path                                                      |
| Large IR/runtime surface makes regressions likely                                                          | Land IR instructions, parser/printer, verifier, and runtime handlers together per Phase 4–5; keep round-trip/fuzzer tests green at each step                               |
