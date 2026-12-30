# Lale Compiler — Security Audit

**Audit date**: 2026-12-30 (release-boundary re-audit; initial audit 2026-09-22)
**Compiler version**: 0.4.0 (audited)
**Status**: Re-audit completed — one dependency advisory warning recorded; output
formatting (LDP-0014) reviewed with no new findings; limitations remain (see
"Limitations")

This document records a security review of the Lale compiler and its reference
interpreter. It is a living document: re-audit at each release boundary, and
update the "Audit date" and findings when the code changes.

## 1. Scope and method

The audit covers:

- The compiler and interpreter in `src/` (parsing, semantic analysis, IR
  generation, and the runtime interpreter).
- The language server in `lale-lsp/`.
- The project's build and dependency configuration (`Cargo.toml`,
  `Cargo.lock`, `Makefile.toml`).

It does **not** cover the browser playground's JavaScript (`demo/`), the editor
extensions' TypeScript, or third-party grammar tooling, beyond what the compiler
links at build time.

The review combined two techniques:

1. **Manual static analysis** — reading the security-relevant paths: the
   interpreter's memory model, the foreign-function-interface (FFI) boundary,
   file I/O, and every `unsafe` block in Rust source.
2. **Automated tooling** — `cargo clippy --workspace -- -D warnings`, the
   project's own silent-error scanner (`cargo run --bin lale-validate`), and
   `cargo audit` (dependency vulnerabilities).

## 2. Threat model

Lale is a **systems language with explicit safety**, and its reference
implementation is an **interpreter that runs Lale programs with the user's own
privileges** — the same trust model as running a Python or Ruby script. The
compiler is **not a sandbox**: a Lale program can read and write files, allocate
memory, and — through the language's explicit-`unsafe` constructs (`pointer to`,
`value at`, `unsafe bitcast`, `unsafe decl`) — perform raw memory access.

The security boundary is therefore the same one the language draws for its
users: **safe code is checked by the compiler; `unsafe` code is the
programmer's responsibility.** This audit focuses on whether the _compiler and
interpreter themselves_ uphold that boundary and fail safely — not on whether an
arbitrary Lale program can do dangerous things (it can, by design).

Attack surfaces considered:

| Surface                      | Exposure                         | Notes                                                     |
| ---------------------------- | -------------------------------- | --------------------------------------------------------- |
| Compiler CLI (`lale`)        | Local; runs user-supplied source | Parses and interprets untrusted source files              |
| Language server (`lale-lsp`) | Local; stdio transport only      | Input comes from the editor (the user); no network socket |
| Browser playground (`demo/`) | Client-side WASI                 | Runs entirely in the browser; no server                   |
| FFI boundary                 | Local                            | Bridges simulated memory to libc                          |

## 3. Summary

| Severity | Count | Result                                         |
| -------- | ----- | ---------------------------------------------- |
| Critical | 0     | —                                              |
| High     | 0     | —                                              |
| Medium   | 1     | §4.2                                           |
| Low      | 2     | §4.5, §4.6 (by design)                         |
| Warning  | 1     | §4.1 dependency advisory (not a vulnerability) |
| Info     | —     | Positive controls in §5                        |

No critical or high-severity issues were found. The dependency scan (§4.1)
found **no known vulnerabilities**, but recorded one `unsound` advisory warning
in a transitive dependency. The §4.4 silent-read finding is resolved; the
remaining findings are one Medium and two Low issues described below.

## 4. Findings

### 4.1 Dependency vulnerabilities — no vulnerabilities; one advisory warning

**Location**: project dependencies (`Cargo.toml`, `Cargo.lock`).

At the 0.4.0 re-audit, `cargo audit` used the local RustSec advisory database
(1352 advisories loaded, `--no-fetch --stale` because the environment had no
network access) and scanned all 166 crate dependencies in `Cargo.lock`. It
reported no known vulnerabilities, but one allowed `unsound` warning:

```text
Crate:     tokio
Version:   1.50.0
Warning:   unsound
Title:     `AsyncFd::new` and related constructors violate I/O safety
Date:      2026-10-13
ID:        RUSTSEC-2026-0386
Dependency tree:
tokio 1.50.0
├── tower-lsp 0.20.0
│   └── lale-lsp 0.1.0
├── tokio-util 0.7.19
│   └── tower-lsp 0.20.0
└── lale-lsp 0.1.0
```

**Impact**: The advisory concerns `AsyncFd::new` and related constructors. The
repository contains no `AsyncFd` usage; the dependency reaches the project only
through `tower-lsp` and the LSP runtime. No known vulnerability is present, but
the advisory should be cleared when an updated compatible `tokio`/`tower-lsp`
release is available.

**Recommendation**: Keep `cargo audit` wired into `cargo make security-check`
and CI, upgrade the resolved `tokio` dependency when patched, and treat any
future vulnerability (not merely an allowed warning) as release-blocking.

The initial 0.1.0 audit reported no vulnerabilities at that time; the earlier
1261-advisory/164-dependency output in the audit history described that run.

### 4.2 Unbounded allocation from program-controlled sizes — Medium

**Location**: `src/interpreter.rs`, `call_extern`, the `read` handler
(approximately lines 2667–2691).

The `read` extern allocates a buffer whose size comes directly from the Lale
program:

```rust
let count = get_int_arg(args, 2, values, 0) as usize;
...
let mut buf = vec![0u8; count];
```

A Lale program can request an arbitrarily large `count` (for example,
`read(fd, buffer, 9223372036854775807)`), forcing a correspondingly large
allocation. The same pattern appears in `mem_read_bytes`, which loops
`0..count` times for the `write` extern.

**Impact**: Denial of service — memory exhaustion or a long-running loop from a
hostile or buggy program.

**Recommendation**: Bound the buffer size (for example, read in chunks, or
reject sizes above a documented limit), or document the interpreter as
untrusted-input-unsafe. This matters most if Lale programs are ever executed
with untrusted input.

### 4.3 `v3_store` / `v3_load` raw-bytes bridge — withdrawn (2026-11-13)

**Former finding** (Medium): the helpers serialized and deserialized `Value`s to
and from raw memory with `unsafe` pointer accesses keyed by IR type, and the
roadmap recorded them as incomplete, so a raw-byte address passed where a
`Value` enum was expected could have been reinterpreted (type confusion).

**Withdrawn because the code no longer exists.** Both helpers had no callers and
were removed as dead code. The interpreter has no raw-byte serialisation path:
`Store`/`Load` move typed `Value`s inside `MemoryManager`, struct fields are
placed at `Module::struct_layout` offsets, and its only real-heap writes are
byte copies of text/binary payloads, which never reinterpret bytes as a `Value`.

Two related concerns remain, and neither is a current finding:

- `unsafe value at` / `unsafe bitcast` still let a program reinterpret memory by
  type with no runtime tag check. That is a deliberate, documented language
  decision gated on `unsafe`.
- An AOT backend must materialise values in canonical little-endian; tracked as
  [T-014] in `doc/TODO.md`.

### 4.4 Silent error swallowing in the FFI `read` handler — resolved

**Location**: `src/interpreter.rs`, `call_extern`, `read` handler.

Reads now propagate each byte store through `?`; a destination region smaller
than the requested count returns the normal runtime error instead of silently
dropping bytes. The read error result remains `-1` for OS read failures.

**Impact**: Previously data could be silently lost; no longer applies.

**Recommendation**: None; keep the error propagation covered by the I/O tests.

### 4.5 Out-of-bounds reads silently truncate — Low

**Location**: `src/interpreter.rs`, `mem_read_bytes` (≈ line 2122).

`mem_read_bytes` reads `count` bytes with `filter_map` over `read_byte`, so an
out-of-bounds read simply produces fewer bytes than requested:

```rust
(0..count)
  .filter_map(|i| mem.read_byte(base, offset + i as i64))
  .collect()
```

**Impact**: A `write(fd, ptr, count)` where `count` exceeds the buffer writes a
silently truncated result, with no indication that data was lost.

**Recommendation**: Detect the truncation (compare the resulting length to
`count`) and surface an error or warning.

### 4.6 No runtime bounds checking on pointer arithmetic — Low (by design)

**Location**: `src/ir_gen.rs` (pointer arithmetic lowering) and the interpreter's
`Add`/`Sub` handlers.

Pointer arithmetic (`ptr + n`, `ptr - n`, `ptr1 - ptr2`) is not bounds-checked at
runtime. This is a documented, intentional design decision — the safety model
states "no runtime bounds checking; the user is responsible for validity" — and
is consistent with the language's explicit-safety philosophy.

**Impact**: None for correct programs; out-of-bounds pointer arithmetic is
undefined behavior for the program, exactly as documented.

**Recommendation**: Keep as-is, but ensure the behavior is clearly documented
(it is, in `doc/ARCHITECTURE.md` §4.5.5 and the pointer-arithmetic section of
`doc/lale.md`).

### 4.7 Output formatting (LDP-0014) — no findings

**Location**: `src/output_format.rs`, formatting hooks in
`src/interpreter.rs`, semantic validation in `src/semantic_analysis/analyzer.rs`,
and IR generation in `src/ir_gen.rs`.

The 0.4.0 release-boundary re-audit reviewed the new formatting feature:

- Format specifications are source syntax validated at compile time; there is
  no runtime format-string parser or format-string injection path.
- Formatting output is bounded by a 16 MiB text limit, and invalid computed
  parameters (`group 0`, `significant 0`), allocation failures, and malformed
  packed specs fail through normal runtime errors rather than silent clamping.
- Text/binary field escaping quotes, backslashes, and control characters in
  composite output; output is explicitly documented as human-readable,
  JSON-shaped, and not a serialization format.
- Pointer addresses are renderable only through `debug`, which is omitted from
  release builds; non-debug pointer formatting is a compile-time error whose
  diagnostic suggests the debug alternative. This limits address disclosure
  (ASLR weakening) to development diagnostics.
- Numeric formatting is locale-independent and exact-binary rounding avoids
  precision-dependent output drift.

**Impact**: No new security finding. The deliberate pointer-formatting policy is
recorded in `doc/lale.md` and LDP-0014; debug logs containing addresses should
still be treated as potentially sensitive.

## 5. Security controls already in place

The project already applies several strong controls, which this audit verified:

- **Clippy as a hard gate** — `cargo clippy --workspace -- -D warnings` passes
  clean. The crates deny `clippy::unwrap_used` and `clippy::expect_used` in
  non-test code, forcing explicit error handling instead of panics.
- **Silent-error scanner** — `cargo run --bin lale-validate` reports
  **0 HIGH, 1 MEDIUM, 155 LOW** silent-fallback patterns at 0.4.0. The HIGH count
  (the class most likely to hide a security-relevant fallback) is zero; the
  single MEDIUM is the warning printer, not a fallback, and the LOW count is
  tracked so it must not increase.
- **Compile-time numeric checking** — integer overflow/underflow on constant
  operands is rejected at compile time, and non-constant arithmetic uses checked
  operations (`CheckedAdd`/`CheckedMul`) that trap rather than wrap.
- **Array bounds checks** — array indexing lowers to a bounds-check instruction
  that reports out-of-bounds access instead of reading adjacent memory.
- **Memory-region overlap detection** — the interpreter warns when a store
  matches multiple overlapping regions rather than silently using the first.
- **Concentrated, documented `unsafe`** — the `unsafe` Rust is confined almost
  entirely to `src/interpreter.rs` and falls into justified categories:
  (a) the FFI boundary (copying strings to/from the real heap for libc calls),
  and (b) allocation/log bookkeeping. The former raw-bytes serialisation bridge
  was removed (§4.3). The interpreter is single-threaded, so the `unsafe impl
Send` on the allocation log is sound.
- **Output formatting controls** — compile-time format clauses, bounded output,
  checked allocation failures, atomic statement output, and debug-only pointer
  rendering (see §4.7).

## 6. Limitations

This audit has known gaps that should be closed in future passes:

- **No fuzzing** — the parser and interpreter have not been fuzzed with
  malformed or hostile input.
- **No formal verification** — the `unsafe` blocks were reviewed by inspection,
  not with tools like Miri or a sanitizer.
- **Language server not deeply reviewed** — `lale-lsp` is stdio-only and
  therefore low-risk, but its request handlers were not exhaustively checked for
  panic-on-malformed-input.

## 7. Recommended follow-ups

1. Bound the FFI `read` buffer size (§4.2).
2. Replace the silent truncation in §4.5. The §4.4 silent error swallowing is
   resolved.
3. Upgrade `tokio` when a compatible release clears RUSTSEC-2026-0386 (§4.1).
4. Run the interpreter under Miri or an address sanitizer to validate the
   `unsafe` code, and add parser fuzzing.
