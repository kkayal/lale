# Lale Runtime ABI Specification

**Status:** Authoritative reference for the Lale runtime ABI and FFI boundary
**ABI version:** 4.0 (function pointers and callback boundary; supersedes 3.0)
**Snapshot:** Lale v0.3.1

This document freezes the runtime contract shared by the interpreter and future
AOT backends.

> **Terminology:** Terms in this specification follow the [Lale Terminology](terminology.md) guide, the project’s terminology standard for Lale documents. For a plain-language, example-driven explanation of _value_, _descriptor_, _storage slot_, _buffer_, _reference_, and _origin_, read it. The terminology guide is non-normative for language rules and may lag behind this specification.

**Design decision:** Lale uses a canonical, private **AAPCS64-based internal ABI**
for Lale-to-Lale code, and the **platform C ABI** at the FFI boundary. Internal
determinism is preserved; native interop is direct.

---

## 1. Versioning

Any change to a layout rule or extern signature is a **breaking change** and
requires a major-version bump with a changelog entry.

| Version | Date       | Summary                                                                                                                                                                                                                                                                                                                                                                  |
| ------- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 4.0     | 2026-12-28 | Typed function pointers (T-023): `fn (...) returns T` is one 8-byte code pointer in the internal ABI, distinct from `pointer`; callbacks crossing the C boundary use a C-ABI thunk model (AOT emits trampolines for address-taken Lale functions).                                                                                                                       |
| 3.0     | 2026-11-19 | The specialised vector types are removed: `vec2<T>`, `vec3<T>`, and `vec4<T>` no longer exist, so their three layout rows are gone. A rank-1 array is the vector representation and a rank-2 rectangular array the matrix representation (LDP-0003 §3.7). Breaking for any consumer that stored or exchanged a vector value.                                             |
| 2.0     | 2026-11-13 | Dynamic-array descriptors replace the fixed-size array type: `array of T` (rank 1, 32 bytes) and `rD array of T` (rank `r > 1`, `8 * (2 + r)` bytes); `inline` fields keep a contiguous fixed layout. Breaking: the array layout row is replaced and the legacy `T[n]` array type spelling is superseded by `array of T` / `inline array of T of n elements` (LDP-0003). |
| 1.0     | 2026-08-16 | First authoritative freeze: AAPCS64 internal ABI + platform C ABI FFI. Supersedes the provisional conservative layout.                                                                                                                                                                                                                                                   |

---

## 2. Internal ABI (AAPCS64-based)

The internal ABI is the layout and calling convention used **only** for
Lale-to-Lale code. It is fixed and deterministic.

### Canonical properties

- **Endianness:** little-endian.
- **Pointers:** 8 bytes.
- **Stack alignment:** 16 bytes at call boundaries.
- **Extended float:** 128-bit quad (`f128`, IEEE binary128); no 80-bit x87.
- **Homogeneous aggregates:** structs whose fields are all the same floating-point
  or short-vector type follow AAPCS64 **HFA/HVA** rules and may be passed in
  FP/SIMD registers.

### Type layout

| Type                                | Size / alignment                                                                                                             |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| `bool`                              | 1 byte (0 = false, 1 = true)                                                                                                 |
| `i8` / `u8`                         | 1 byte                                                                                                                       |
| `byte`                              | 1 byte                                                                                                                       |
| `i16` / `u16` / `f16`               | 2 bytes, 2-byte aligned                                                                                                      |
| `i32` / `u32` / `f32`               | 4 bytes, 4-byte aligned                                                                                                      |
| `i64` / `u64` / `f64`               | 8 bytes, 8-byte aligned                                                                                                      |
| `char`                              | 4 bytes, 4-byte aligned                                                                                                      |
| `pointer`                           | 8 bytes, 8-byte aligned                                                                                                      |
| `fn (...) returns T`                | 8 bytes, 8-byte aligned code pointer (not a data pointer, not dereferenceable)                                               |
| `ref of T` / `readonly ref of T`    | 8 bytes, 8-byte aligned: pointer to a descriptor copy (count-carrying target) or to the origin storage slot (storage target) |
| `f128` (future)                     | 16 bytes, 16-byte aligned                                                                                                    |
| `lexicon of K to V` (internal only) | 56-byte descriptor (LDP-0005 §3.7), 8-byte aligned; no C layout                                                              |
| `array of T` (rank 1)               | 32 bytes: `{ ptr, rank, count, capacity }`, 8-byte aligned                                                                   |
| `rD array of T` (rank r > 1)        | `8 * (2 + r)` bytes: `{ ptr, rank, count_1 ... count_r }`, 8-byte aligned                                                    |
| `inline array of T of n elements`   | `n * sizeof(T)` contiguous bytes, alignment of `T`                                                                           |
| struct                              | fields in declaration order, AAPCS64 padding/alignment                                                                       |
| enum, as a value                    | one `i64` discriminant word plus a payload region sized for the widest variant                                               |
| enum variant struct (compiler-only) | discriminant at offset 0; **every payload field starts on an 8-byte boundary**, regardless of its natural alignment          |

A variant struct is internal: it is how the compiler writes and reads an enum's
payload, never a type a C caller sees. Its word alignment is what lets the enum's
fixed slot of eight-byte words represent a sub-word field (`i8`, `bool`, `u8`)
whose natural position would not fall on a word boundary. Ordinary structs keep
their natural AAPCS64 layout.

**References.** A reference value is always one 8-byte pointer, aligned to 8
bytes, whatever its target type:

- A **count-carrying** target (`array of T`, `text`, `binary`) points at a
  materialised copy of the target's descriptor; the descriptor's payload bytes
  remain shared with the origin.
- A **storage** target (scalars, `pointer`, struct, enum, `T?`, `lexicon`) points
  at the origin's storage slot, so reads and writes go through that slot.

`readonly` is a **compile-time-only** capability. There is no runtime bit in the
8-byte value; a writable and a `readonly` reference have identical bits, and the
writable form may be passed where a `readonly` one is expected. `readonly` denies
writes through that holder only; the owner, another alias, or the foreign side
may still mutate the target.

### Optional type `T?`

`T?` is represented as a two-field struct:

```text
T? = { is_present: bool, value: T }
```

with AAPCS64 field layout (declaration order, natural alignment and padding).
`is_present` is `bool` (1 byte); `value` begins at `align_up(1, align(T))` and the
whole optional is rounded up to `align(T)`:

| `T`                               | `is_present` offset | `value` offset | size |
| --------------------------------- | ------------------- | -------------- | ---- |
| `i8` / `u8` / `bool` / `byte`     | 0                   | 1              | 2    |
| `i16` / `u16` / `f16`             | 0                   | 2              | 4    |
| `i32` / `u32` / `f32` / `char`    | 0                   | 4              | 8    |
| `i64` / `u64` / `f64` / `pointer` | 0                   | 8              | 16   |

---

## 3. The `text` type

`text` is a **fat pointer** struct:

```text
text = { ptr: pointer, bytes: u64, chars: u64 }
```

- Logical layout: `ptr` at offset 0, `bytes` at offset 8, `chars` at offset 16 (24 bytes total).
- `ptr` points to UTF-8 bytes, null-terminated at `ptr[bytes]`.
- `bytes` is the byte length (O(1) length, binary safety).
- `chars` is the Unicode scalar-value (code point) count.
- At the FFI boundary, `text` is **not** a C type; it is marshaled to `ptr + bytes`
  or a NUL-terminated C string as needed. `chars` is not marshaled.

### 3.1 The `binary` type

```text
binary = { ptr: pointer, bytes: u64 }
```

- Logical layout: `ptr` at offset 0, `bytes` at offset 8 (16 bytes total).
- `ptr` points to raw bytes; `bytes` is the byte length.
- **No** null terminator and **no** code-point counter — these are the only
  differences from `text`.
- `binary` is compiler-managed and owned like `text` (auto-freed at scope exit,
  deep-copied on by-value parameters).
- At the FFI boundary, `binary` is marshaled to `ptr` (a `void*`) plus `bytes`
  (a `size_t`); it has no C representation of its own.

### 3.2 The dynamic array

An owned array value carries a _descriptor_: a small record that says
where the elements are and how many there are. The descriptor is the value; the
elements live in a separate buffer the descriptor points at. A rank-1 descriptor
is four 8-byte words; a rectangular descriptor is `2 + r` words for rank `r`,
because it carries one count per dimension and no capacity. An `inline` array
field has no descriptor at all (see below).

```text
array of T    = { ptr: pointer, rank: u64, count: u64, capacity: u64 }
2D array of T = { ptr: pointer, rank: u64, count_1: u64, count_2: u64 }
rD array of T = { ptr: pointer, rank: u64, count_1: u64, ..., count_r: u64 }
```

- **Rank 1** is 32 bytes: `ptr` at offset 0, `rank` at 8, `count` at 16,
  `capacity` at 24. `count` is the live number of elements and is what source
  code reads as `.elements`.
- **Rank `r > 1`** is `8 * (2 + r)` bytes: `ptr` at 0, `rank` at 8, then one
  `count_i` word per dimension starting at 16. A rectangular descriptor has
  **no capacity**, because a rectangular array is always compact.
- `count_i` is the live size of dimension `i` in elements, and count fields are
  element counts: physical units never affect layout. `.elements` is zero when
  any extent is zero, otherwise the product of all `count_i` values.
  `.dimensions` returns those values in a new, independent rank-1 array, so
  `.dimensions[i]` is `count_i`.
- The buffer holds exactly `product(count_i)` element slots in compact row-major
  order, so `ptr` exposes a dense, C-compatible block.
- A **jagged** array (`array of array of T`) is a rank-1 array whose elements
  are themselves descriptors; each inner array owns its own buffer.
- The stored `rank` must agree with the static type. A mismatch is rejected at
  any boundary that accepts a Lale array descriptor, including a call across
  compiled-module boundaries. At the platform C boundary an array is passed as a
  data pointer plus scalar counts, not as this descriptor, so the stored `rank`
  is neither received nor validated there. Rank never changes at run time.
- An `array of T` **owns** its buffer; it is freed at scope exit.
- A **reference** to an array is non-owning and cannot resize.
  - A `ref of array of T` to a descriptorless origin (an `inline` field or an
    FFI `ref` result): `capacity = count` is synthetic metadata describing what
    the reference may read, not a claim about the foreign allocator. A
    zero-count **rank-1** reference keeps the origin pointer verbatim instead of
    nulling it (F1.01, F1.07); a rectangular zero-product descriptor has a null
    `ptr` (F1.03).
  - `ref to` an owning rank-1 array: the reference value points at a materialised
    copy of the origin's descriptor, so `capacity` is the origin's capacity and
    may exceed `count`.
  - `ref to` a rectangular array: the reference value points at a copy of the
    descriptor counts; there is no capacity to copy.
- An owning array with a zero-product shape has a **null `ptr`** and no payload
  allocation. That invariant applies to owning arrays only; a zero-count
  reference keeps its origin pointer, as described above.
- A rectangular array has **no spare capacity**: resizing it to a
  nonzero-product shape allocates a fresh compact buffer, moves the surviving
  elements, destroys the dropped ones, and releases the old buffer only once the
  transfer is safe.
- An `inline array of T of n elements` field has **no descriptor**: its
  elements are inline bytes in the enclosing struct, and field access yields a
  reference.
- Descriptor fields are **read-only** from source code. For rank 1,
  `capacity >= count`; `grow` never decreases capacity and `shrink` never
  increases it. Descriptor layout is fixed per rank so independently compiled
  Lale modules agree.

#### Layout invariants

- **Pointer width.** A `pointer` and every descriptor `ptr` are 8 bytes,
  8-byte aligned. The 1.0.0 supported hosts are 64-bit; `usize` / `isize`
  arrive in 2.0.0.
- **Words.** Every `rank`, count, and `capacity` word is an 8-byte `u64`,
  emitted little-endian, with no padding between words. The descriptor size is
  therefore exactly `8 * 4` for rank 1 and `8 * (2 + r)` for rank `r > 1`.
- **Alignment and padding.** A struct containing a descriptor follows AAPCS64
  field order and natural alignment; a descriptor adds no padding beyond its
  8-byte words. An `inline` array's size is `n * sizeof(T)` with the alignment
  of `T`, and the enclosing struct's padding follows AAPCS64.
- **Ownership.** The descriptor does not record an allocator. An owning array's
  buffer is compiler-managed and released by the array's destructor; a
  `ref` / `readonly ref` is non-owning and never freed. At the FFI boundary the
  declaration decides: `copy` takes ownership of a Lale-owned deep copy, `ref`
  keeps foreign ownership and is never freed (see §4).
- **Versioning.** A change to any of these layout rules is a breaking ABI
  change under §1. Cross-compiler-version compatibility of the descriptor is a
  separate promise and is not added by this subsection.

---

## 4. FFI boundary (platform C ABI)

Extern functions declared via `import fn` use the **host platform's C ABI** —
not the internal AAPCS64 ABI. The reverse direction, a function exported to C
with `export C fn`, uses the same C ABI and the same type mapping (LDP-0003
§3.3).

Extern symbols are **plain C names** — no mangling, no overloading; see
`doc/ARCHITECTURE.md` §4.6 "Symbol Naming: Mangled Internals vs. Plain-C Externs".
An `export C fn` is named the same way: its IR function and linker symbol are
the plain name, while its symbol-table key stays mangled (that key also scopes
its parameters).

- Integer/float args and returns map directly to their C equivalents.
- `pointer` maps to a C pointer.
- `fn (...) returns T` (a typed function pointer) maps to a C function pointer
  with the compatible signature. A Lale function's address passed to C is
  always called through a **C-ABI thunk**: the AOT backend emits a trampoline
  adapting the private Lale ABI to the platform C ABI, so a function's ABI
  never depends on how it is used. The interpreter can emulate only a fixed
  allowlist of callback-taking externs; an extern outside that allowlist is
  rejected explicitly rather than silently.
- Boolean `bool` maps to a C `_Bool`-compatible 1-byte value.
- `text` is marshaled (it has no C representation).
- `T?` and other Lale-only types are marshaled to C-compatible forms.
- A reference (`ref of T` / `readonly ref of T`) has **no C representation** and
  is rejected as an `import fn` or `export C fn` parameter (including when
  nested in a struct or other aggregate). Every Lale parameter is passed by
  value (LDP-0012); a C function that needs to mutate caller storage takes a
  `pointer` parameter instead. The import-only return contracts
  (`returns ref of …` / `returns readonly ref of …`) are the sole exception and
  are described below.
- A `lexicon of K to V` has **no C layout** and no language-defined serialisation
  format, and is rejected as an `import fn` or `export C fn` parameter or return
  type, including when nested in a struct, enum, optional, or array.

**An `export C fn` has no marshalling layer**: the declaration is the C
signature, so only types with a C layout may appear in it. The permitted set
and the rejected forms are enumerated in LDP-0003 §3.3; this section fixes
their layout. `array of T`, `text`, `binary`, `T?`, enums, references,
`lexicon of …`, `f16`, and `char` are rejected, and a `type` is accepted only
when every field is (an `inline array` field is a contiguous block). Passing an
array to C takes two explicit parameters, a `pointer` and an element count;
every such call uses the ordinary argument rules.

### Imported return contracts (arrays, `text`, `binary`)

A foreign function that returns an array, `text`, or `binary` returns a **bare
pointer** (`void *`). There is no marshalling layer: the declaration binds the
result's count to one of the declared parameters, and Lale code builds the
descriptor after the call (LDP-0003 §3.3.2, §4.2.5).

| Declaration                                          | Foreign return    | Lale value                                    | Ownership                     |
| ---------------------------------------------------- | ----------------- | --------------------------------------------- | ----------------------------- |
| `returns ref of array of i32 of n elements`          | `int32_t *`       | `ref of array of i32`, `count = n`            | non-owning; never freed       |
| `returns readonly ref of array of i32 of n elements` | `const int32_t *` | `readonly ref of array of i32`                | non-owning; Lale never writes |
| `returns copy array of i32 of n elements`            | `int32_t *`       | `array of i32`, `count = n`                   | Lale-owned deep copy          |
| `returns ref of 2D array of f64 of r by c elements`  | `double *`        | `ref of 2D array of f64`, dimensions `[r, c]` | non-owning; never freed       |
| `returns ref of text of n chars`                     | `char *`          | `ref of text`, `chars = n`                    | non-owning; never freed       |
| `returns copy text of n chars`                       | `char *`          | `text`, `chars = n`                           | Lale-owned deep copy          |
| `returns ref of binary of n bytes`                   | `void *`          | `ref of binary`, `bytes = n`                  | non-owning; never freed       |
| `returns copy binary of n bytes`                     | `void *`          | `binary`, `bytes = n`                         | Lale-owned copy               |

Each extent names a **`u64` parameter** of the declaration; its runtime value is
the count. An array states its extents inside its type (`of n elements`, one per
dimension, outermost first); `text` and `binary` state one count after the type
(`of n chars`, `of n bytes`). A `copy` deep-copies the buffer (per element when
the element type owns heap data); a `ref` / `readonly ref` materialises the
descriptor in a Lale frame slot and yields an 8-byte non-owning reference value
pointing at it.

**Zero and null rules at the boundary** (LDP-0003 §3.3.2, §4.2.5; conformance
rows F1.01–F1.07):

- A **non-empty** result (`n > 0`) with a **null** pointer is a runtime contract
  violation. The runtime aborts before reading through the pointer.
- A **zero-count rank-1 `ref`** keeps the returned pointer verbatim, whatever it
  is. The program needs `x.ptr` to release the buffer through the library's own
  deallocator; `free` is wrong for a library-allocated buffer.
- A **rectangular zero-product** result (any extent zero) has a null descriptor
  `ptr`. A stray non-null return is the foreign side's contract breach: Lale
  drops it, accepts the empty value, and never frees it (F1.03).
- A zero-product **`copy`** also stores a null `ptr`; an owning value must never
  alias the library's buffer.
- A **`text`** result is scanned to the declared code-point count and must have a
  NUL terminator at the resulting byte length. No UTF-8 validation is performed,
  and a short or hostile buffer is read out of bounds before the failure fires;
  bind untrusted data as `binary of n bytes` instead. `chars == 0` builds an
  empty descriptor without dereferencing the pointer.

`readonly ref` is a Lale-side marker only: it is a compile-time capability with
no runtime bit in the reference value. It cannot stop the foreign side (or
another alias, or another thread) from mutating the buffer, so it does not
license optimisation that assumes the data is stable. The returned reference
value itself uses the same 8-byte representation described in §2.

**Units at the boundary.** A mismatch against a **declared** parameter unit is
an error. Passing a unit-carrying value to a **unitless** foreign parameter
warns, because the foreign side cannot check it. Examples are `xs.elements`
(`<elements>`) and the `bytes` field of `text` / `binary` (`<bytes>`). Declaring
the unit in the import signature turns the case into a checked error.

### Allowed extern set

The interpreter dispatches through a single `call_extern`. The allowed externs are:

| Name                     | Signature                                         | Notes                                                 |
| ------------------------ | ------------------------------------------------- | ----------------------------------------------------- |
| `write`                  | `(i32 fd, ptr<i8> buf, i64 count) -> i64`         | POSIX write                                           |
| `read`                   | `(i32 fd, ptr<i8> buf, i64 count) -> i64`         | POSIX read                                            |
| `open`                   | `(ptr<i8> path, i32 flags, i32 mode) -> i32`      | file descriptor (opaque)                              |
| `close`                  | `(i32 fd) -> i32`                                 | 0 / -1                                                |
| `lseek`                  | `(i32 fd, i64 offset, i32 whence) -> i64`         | POSIX lseek                                           |
| `malloc`                 | `(u64 size) -> ptr<i8>`                           | alias for `__lale_malloc_u64`                         |
| `free`                   | `(ptr<i8>) -> void`                               | alias for `__lale_free_pointer`                       |
| `pow`                    | `(f64 base, f64 exp) -> f64`                      | floating exponentiation                               |
| `puts`                   | `(ptr<i8>) -> void`                               | C puts                                                |
| `strtod`                 | `(ptr<i8> nptr, ptr<i8> endptr) -> f64`           | C strtod                                              |
| `strtol`                 | `(ptr<i8> nptr, ptr<i8> endptr, i32 base) -> i64` | C strtol                                              |
| `strtoul`                | `(ptr<i8> nptr, ptr<i8> endptr, i32 base) -> u64` | C strtoul                                             |
| `clock_gettime`          | `(i32 clock_id, ptr<i8> tp) -> i32`               | POSIX clock_gettime (writes timespec)                 |
| `__lale_exit`            | `(i32 code) -> void`                              | program termination                                   |
| `__lale_malloc_u64`      | `(u64 size) -> ptr<i8>`                           | dynamic allocation                                    |
| `__lale_free_pointer`    | `(ptr<i8>) -> void`                               | dynamic deallocation                                  |
| `__lale_read_line`       | `() -> %text`                                     | read one line from stdin as `text`                    |
| `__lale_timestamp`       | `() -> %text`                                     | runtime UTC timestamp (ISO-8601)                      |
| `__lale_log_level`       | `() -> i32`                                       | log-level threshold (0..3)                            |
| `__lale_text_scan_bytes` | `(ptr<i8> buf, u64 chars) -> u64`                 | FFI `text` return: byte length of `chars` code points |

`__lale_text_scan_bytes` is the runtime half of a contracted `text` return
(LDP-0003 §3.3.2). The foreign declaration binds the code-point count to a
parameter (`returns ref of text of n chars`), but the `text` descriptor also
needs a byte length. The hook counts leading bytes until it has seen `chars`
UTF-8 code points, then requires a NUL terminator at exactly that byte and
returns the byte count. It performs no UTF-8 validation. `chars == 0` returns
zero without dereferencing `buf`, so an empty result may carry a null pointer; a
null buffer with `chars > 0`, too few code points, or a wrong terminator is a
fatal runtime error. An AOT runtime must implement the same scan for the same
reasons the interpreter does — it is ABI, not an interpreter convenience.

`__lale_read_uptime()` is **not** a C extern. It is declared in `builtins.lale` as an `import fn` hook and implemented in `core.lale` as an `export fn` wrapper around `clock_gettime`. On full-conformance platforms its suspend-inclusive monotonic clock is `CLOCK_BOOTTIME` (Linux/Android), `mach_continuous_time` (macOS), or `QueryInterruptTimePrecise` (Windows); the compiler knows only its `u64 in <ns>` signature — clock resolution and suspend reconciliation are platform concerns (see `doc/proposals/LDP-0002-builtin-uptime.md`).

**Conformance levels.** A platform declares one of two levels for this hook (normative definition: `LDP-0002` §5):

| Level       | Platforms                                                                                                                                     | Guarantees                                                                                                 |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| **Full**    | Linux/Android (`CLOCK_BOOTTIME`), macOS (`mach_continuous_time`), Windows (`QueryInterruptTimePrecise`), bare metal with an always-on counter | Non-decreasing; includes suspended time; reference point is the platform's boot epoch                      |
| **Reduced** | WASI/browser (`CLOCK_MONOTONIC`), bare metal without an always-on counter or whose timebase starts after reset                                | Non-decreasing; may exclude suspended time; reference point is when the runtime's clock became operational |

A platform that can satisfy the full contract must implement it. A reduced level is a declared limitation, not a silent substitution.

**Darwin uses a Mach call, not a C extern.** macOS exposes no `clock_gettime` clock that includes suspended time. The platform call is `mach_continuous_time()`, with `mach_timebase_info()` supplying the tick-to-nanosecond conversion. These two Mach functions are non-C entries in the platform boundary (`doc/ARCHITECTURE.md` §4.8), and supporting them in the interpreter is a deliberate exception so that AOT and interpreted behaviour remain identical.

**WASI uses `clock_time_get`.** WASI preview1 has no POSIX `clock_gettime`. The platform call is `clock_time_get(CLOCK_MONOTONIC, …)`, which excludes suspend and counts from instance start — reduced conformance. It is the WASI counterpart of the Mach entry above.

`__lale_error` is **not** an extern. It is the internal runtime-error path
(`lale_error_and_abort`) for bounds violations, division by zero, absent-optional
unwrap, and checked-overflow traps.

**Deliberately excluded:** the buffered C stdio family (`fopen`, `fread`,
`fwrite`, `fclose`, `fseek`) is **not** part of the FFI boundary. Lale stdlib
builds buffered/stream abstractions **in Lale** on top of the single unbuffered
`open`/`read`/`write`/`close` boundary, avoiding a POSIX-and-C-stdio duplication.

---

## 5. Known gaps

- The byte-level FFI paths use host-native byte order rather than explicit
  `to_le_bytes`/`from_le_bytes`; the AOT backend must use the canonical
  little-endian order when it materialises values in memory (tracked in
  `doc/TODO.md` [T-014]). The unused `v3_store`/`v3_load` helpers this gap
  previously named have been removed.
- Struct and optional layout follow this table: `Module::struct_layout` computes
  field offsets, padding, and alignment, and the interpreter and FFI layers share
  it. `T?` is `{ is_present: bool, value: T }` packed per AAPCS64 (`bool` at 0,
  `value` at `align_up(1, align(T))`); `Module::optional_payload_offset` exposes
  the payload offset so the interpreter's intrinsic `Some`/`none` pair and the
  named `optional_<T>` struct agree by construction.
- Dynamic-array descriptors (§3.2) **are** produced by the compiler as part of
  the LDP-0003 implementation; the source language uses `array of T`.

---

## 6. FFI return conformance (LDP-0003 Group F1)

The acceptance rows for a foreign array / `text` / `binary` return. "Interpreter
coverage" names the test that exercises the row today; the Tier A fixtures in the
proposal use native C stubs, which the interpreter-only tree does not build.

| ID    | Foreign result                                    | Required behaviour                                                  | Interpreter coverage                                             |
| ----- | ------------------------------------------------- | ------------------------------------------------------------------- | ---------------------------------------------------------------- |
| F1.01 | `(NULL, 0)`                                       | valid empty rank-1 value; no dereference, no failure                | shared path with F1.07; no null-returning hook exists yet        |
| F1.02 | `(NULL, 5)`                                       | runtime contract error, not a read through null                     | emitted check pinned by `the_non_empty_null_contract_is_emitted` |
| F1.03 | rectangular zero-product with a non-null pointer  | descriptor `ptr` null, value accepted, stray allocation never freed | `rectangular_zero_product_drops_a_stray_pointer`                 |
| F1.04 | rectangular zero-product with `NULL`              | accepted, clean                                                     | same path as F1.03                                               |
| F1.05 | `xs.elements` to a unitless foreign `count`       | warning naming the unit and the declared-unit fix                   | `element_count_passed_to_a_unitless_foreign_parameter_warns`     |
| F1.06 | declared `in <elements>`, caller passes `<bytes>` | error, not a warning                                                | `a_declared_foreign_unit_turns_the_mismatch_into_an_error`       |
| F1.07 | zero-count rank-1 `ref`, then `lib_free(x.ptr)`   | `x.ptr` round-trips the library's pointer                           | `zero_count_ref_preserves_the_origin_pointer`                    |
