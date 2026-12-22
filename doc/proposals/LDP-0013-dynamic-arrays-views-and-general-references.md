---
number: LDP-0013
title: Dynamic Arrays, Views, and General References
status: accepted
scope: language
milestone: 1.0.0
author: Kağan Kayal
decided-by: Kağan Kayal
created: 2026-12-21
decided: 2026-12-23
implemented: null # accepted 2026-12-23; implementation pending further testing
supersedes: LDP-0003
superseded-by: null
docs-touched:
  - AGENTS.md
  - doc/ARCHITECTURE.md
  - doc/ABI_SPECIFICATION.md
  - doc/lale.md
  - doc/roadmap.md
  - doc/TODO.md
  - doc/stdlib.md
---

# Dynamic Arrays, Views, and General References

> **Terminology:** Terms in this record follow the [Lale Terminology](../terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the terms used here — variable, binding, storage slot, origin, descriptor, reference, copy, and move — read it. The terminology guide is non-normative for language rules; this record defines the rules.

## Contents

- [1. Objective](#1-objective)
- [2. Definition](#2-definition)
- [3. Rules](#3-rules)
- [4. Implementation boundary](#4-implementation-boundary)
- [5. Alternatives considered](#5-alternatives-considered)
- [6. Consequences](#6-consequences)
- [7. Acceptance criteria](#7-acceptance-criteria)
- [8. Open points](#8-open-points)
- [Annex A --- View parameter passing (resolved)](#annex-a-----view-parameter-passing-resolved)
- [Annex B --- Fallible allocation and resizing](#annex-b-----fallible-allocation-and-resizing)

## 1. Objective

Lale needs dynamic arrays, and this proposal decides how the array family is
stored and spelled: `array of T` for one-dimensional arrays, `2D array of T`
and higher ranks for contiguous rectangular blocks, and nested
`array of array of T` for jagged shapes. The decision that shapes everything
else is the storage model — one contiguous row-major block for rectangular
arrays, not one allocation per row. Non-owning access is introduced in two
steps: a narrow whole-range reference in 1.0.0, and ranged views in 2.0.0.

Non-owning access (access that never frees the storage it touches) is
not all-or-nothing. Lale 1.0.0 uses non-owning access through
**references**, whose type is `ref of T` (§3.1.4), produced by reading an
`inline` field, by an FFI `ref` return, or explicitly by `ref to x`, and
through `readonly` references (with the view layer, `readonly` views
too), which forbid writes through the holder. There is no `ref`
parameter pass mode (LDP-0012): a parameter that needs non-owning
access declares a reference type and the caller writes `ref to x`. What
§3.5 defers is the _ranged_ view --- a sub-range window with its own
freeze and invalidation rules --- not non-owning access as such.

Three concerns are often conflated but are kept separate here:
**ownership** (who frees a buffer), **references** (non-owning access),
and **storage layout** (where bytes live). The array type unifies their
_surface syntax_ without pretending they have identical semantics.
The version plan (§6.2) lists what lands in which version.

The **type notation** is part of this document: how the array type is
spelled, and where the element count is written (§2.1.9--§2.1.13). It was
reviewed separately and is merged here in full; the earlier standalone
rationale document has been retired, with its surviving arguments folded
into §2.1.9 and §2.1.11.

### 1.1 The idea

Lale has one array family: `array of T` for a one-dimensional dynamic
array, `2D array of T`, `3D array of T`, and so on for **contiguous
rectangular blocks**, plus nested `array of array of T` when a jagged
shape is wanted. An array value is carried as a **descriptor** --- a
small structure that travels alongside the data and records its address and
runtime shape --- so one type serves different counts and extents. This
is the whole point:

- **The count is a runtime property.** A function such as `sum`
  accepts an array of any count without generics, because the count
  travels _with_ the value instead of being baked into its type.

```lale
fn sum(xs as array of i32) returns i32
    var total as i32 = 0
    loop var i as u64 from 1 to xs.elements
        total = total + xs[i]
    end loop
    return total
end fn

var a as array of i32 = [10, 20, 30, 40, 50]
var b as array of i32 = [1, 2, 3]

write sum(a)   // 150
write sum(b)   // 6
```

`a` and `b` are the **same type**: `array of i32` (§2.1.9). The element
count lives in the value, not in the type, so `sum(a)` needs no
conversion. The same principle applies to rectangular arrays: their rank
is part of the type, but their extents are runtime properties of the
value.

A later layer adds the **view**, a non-owning window onto a sub-range of
an array (or of `text` / `binary`), so a function can read part of an
array without copying it. Views are a separate feature (§3.5) and
are not required by the array type itself.

**A note on cost.** Each of `sum(a)` and `sum(b)` deep-copies its
argument --- Lale passes arrays by value (§3.1.1), so the elements are
duplicated, not shared. Because the `sum` parameter is copied at every
call, the compiler warns once at the function definition; writing `copy`
before the parameter (`copy xs as array of i32`) silences the warning by
acknowledging the copy. To skip the copy entirely, declare the parameter
as a reference type `xs as ref of array of i32` (§3.1.4) and pass
`ref to a` at the call site; use `readonly ref of array of i32` for a
cheap read-only reference.

## 2. Definition

### 2.1 The array type

The type is **spelled** `array of T` --- one type, whatever the element
count (§2.1.9). The word is **"array"**, not "list": Python's `list` is
heterogeneous and holds pointers to boxed objects, while this type is
homogeneous, contiguous, and growable, like Julia's `Array{T,1}`. The
same array family also represents vectors and rectangular matrices; Lale
does not need separate built-in vector or matrix storage types (§3.7).

#### 2.1.1 One type, runtime count

There is exactly one array type: **`array of T`** for an element type
`T` (§2.1.9). There is no separate fixed-size array type. The element
count is **never part of the type** --- it belongs to the value --- so a
declaration supplies it through its initialiser (§2.1.10), or, where no
value exists, through the extent clause after the type (§2.1.11). Either
way its count is whatever `.elements` reports at runtime.

The one type has one default representation: **heap-allocated** (§6.1.2)
--- the buffer lives in long-lived memory that is freed only when the
array is finished with it. A compiler may instead place the buffer in a
fixed-size **stack** slot --- memory tied to the current function call
and reclaimed automatically when the function returns --- when it can
prove that the count never changes (§6.1.3). This is an optimisation,
never a semantic guarantee. The `inline` modifier (§3.2.1) **enforces**
the fixed-size form for a struct field, laying the elements out as the
field's own bytes so the field matches a C array member; but `inline`
exists only for the C FFI context, so a Lale programmer cannot force the
optimisation on an ordinary variable.

#### 2.1.2 Declaration and initialisation

Arrays must be **completely initialised** (`ARCHITECTURE.md §5.10`) ---
no element may be left with a garbage value. Ordinary arrays are
initialised from an explicit element list or a uniform fill; the empty
array is the explicit empty literal `[]`. A rectangular shape whose total
count is zero may instead be stated directly with an extent clause
(§2.1.11).

```lale
// Explicit elements: the number of listed values gives the element count
var primes as array of i32 = [2, 3, 5, 7, 11]        // 5 elements

// Explicit empty array: [] means zero elements
var empty as array of i32 = []

// Uniform fill: the extent clause says how many, `filled with` says what
var zeros as array of f64 of 1000 elements filled with 0
var grid as 2D array of f64 of 3 by 4 elements filled with 0
```

There is exactly **one** source of truth for the element count. An
initialiser that lists elements states it by how many it lists; a uniform
fill states it in the extent clause. A count can therefore never disagree
with a value (§2.1.10), and the old "declared 6, literal 5" mismatch
cannot arise. A zero-product rectangular declaration states the shape
explicitly and has no element values to initialise (§2.1.11).

The fill is a **declaration clause, never an expression**: it has no
brackets, it cannot appear inside another expression, and it cannot be
assigned. Where a uniform array is needed in expression position --- as an
argument, a return value, or an assignment --- bind it to a variable first.

**Fill evaluation.** `of N elements filled with expr` evaluates `N`
exactly once. When every extent is nonzero, it evaluates `expr` exactly
once and replicates the result into every element --- for a rank-`r`
rectangular array, over the whole block in row-major order. An element
type that owns its buffer (a nested array, `text`, `binary`, or a struct
owns one of these) gets a **deep copy** of the evaluated result in each
element, so the elements are independent.

A **statically** zero extent with `filled with` is a compile-time error:
no element exists to be initialised, so the clause can never run. A count
that is zero only at run time yields the empty array and **does not
evaluate `expr`**.

**`[]` is the empty-array literal.** `[0]` is a one-element array
containing zero, and `[0, 0]` a two-element array --- the element list
means exactly what it lists. There is no special reservation and no need
to spell a one-element zero with a fill --- a one-element fill is written
`of 1 elements filled with 0`. Nesting is unambiguous: `[]` is
empty and `[[0]]` is a 1 × 1 matrix containing zero.

When an array must start uninitialised, the `unsafe` declaration states
that explicitly --- and since there is no value to read a count from,
the count is written after the type (§2.1.11):

```lale
fn reserve() returns nothing
    unsafe decl buffer as array of i32 of 1000 elements   // the programmer must fill it before reading
end fn
```

That declaration creates an array whose `.elements` is **1000 immediately**
--- the elements are the programmer's responsibility, exactly as with
`unsafe decl x as i32`. The `unsafe` is on the declaration; Lale does
not track which elements have been written, so initialising every
element before use is the programmer's obligation, not a compiler
guarantee. A systems language must allow this, and it is explicitly
marked `unsafe`.

At **module scope**, `unsafe decl` is restricted to a **zero-product shape**:
module-level storage is static data, so a nonzero payload would have to be
allocated when the program loads (§2.1.6). The declaration above is therefore a
compile error at module scope and must stay inside a function;
`unsafe decl m as 2D array of i32 of 3 by 0 elements` is accepted there because
it has no element slots.

Because `unsafe decl` requests uninitialised storage, it cannot also
supply a fill: `unsafe decl b as array of i32 of 1000 elements filled
with 0` is a compile error.

In 1.0.0 `unsafe decl` is restricted to **cleanup-free element types**.
If the element type itself needs destruction --- a nested array, `text`,
`binary`, an optional, or a struct containing any of these --- an
uninitialised element's garbage bytes could be followed by the
destructor, so such a declaration is rejected (§8.1.2).

**Optional arrays.** The marker binds to the **outermost** array: `array of
i32?` is an optional array of `i32`, and `array of array of i32?` an optional
outer jagged array. An element type cannot carry the marker, so an array whose
elements are optional has no spelling in 1.0.0.

An optional array is built from `nothing` or from an array value, which is
wrapped automatically: `var o as array of i32? = nothing` and
`var o as array of i32? = [1, 2, 3]` are complete initialisations. `has value` /
`has no value` test presence, `value of` unwraps a present optional, and
`o == nothing` / `o != nothing` are the expression forms of the same test
(either operand order). An optional array type is accepted wherever an owning
array type is accepted:
local and global declarations, by-value parameters, returns, and struct fields.
A module-level optional array follows §2.1.6 --- its initialiser must be a
compile-time constant. §3.1.2 states the copy, move, reassignment, and
destruction rules.

**Assignment wraps too.** Initialisation and assignment follow the same rule,
so a non-optional value assigned to an optional target is wrapped rather than
stored raw: `o = [4, 5]` makes `o` present with that payload, exactly as the
declaration `var o as array of i32? = [4, 5]` does. The target's presence flag
is therefore never overwritten by a payload word. Assigning an optional value
(`o = p`, `o = nothing`) stores it as it stands. The same rule applies to every
optional target: a local or imported variable, a storage reference
(through `value at r`), a struct field (including a nested field path), and
an array element.

#### 2.1.3 Element count, dimensions, and capacity

`xs.elements` is the read-only **total number of elements** covered by an
array value, carrying the `<elements>` unit. `xs.dimensions` returns an
ordinary, independent rank-1 array of `u64 in <elements>` containing the
size of each dimension in order. The returned array has `xs.rank` elements; its own `.elements`
therefore reports the rank. For a rank-1 array, `.dimensions` is a
one-element array containing its extent `n`. When `n` is zero, that
value is `[0]` --- a one-element array containing zero, distinct from the
empty array `[]`.
For a rectangular 3D array with
shape `1 × 3 × 2`, `.dimensions` is `[1, 3, 2]`; after selecting its
first index, `m[1].dimensions` is `[3, 2]`. The dimensions array is a
value, not an alias to the descriptor, so modifying that returned array
does not modify the source array. Even an empty rank-1 array has one
dimension: its `.dimensions` value has one element, `0`. For a jagged
nested array, `.dimensions` reports only the outer array's extent; it
does not imply a rectangular shape for the nested rows. `xs.rank` is a
unitless `u64` --- the number of dimensions, not a count of elements.

There are **no `count of` or `capacity of` operators**. The source-level
properties `.elements`, `.dimensions`, `.rank`, `.ptr`, and (rank 1 only)
`.capacity` are read-only; `.elements` and `.dimensions` are properties,
not necessarily physically stored fields. The ABI descriptor retains a field named
`count` for the rank-1 element count, and `count_i` fields for rectangular
dimension counts; these are representation names, not source-level
property names (§6.1.1, §4.2.4). `.elements` maps to the rank-1 `count`
field and is computed as the product of `count_i` for a rectangular
array. `.dimensions` maps to those per-dimension counts.

A compiler may fold `.elements`, `.dimensions` components, `.rank`, or
`.capacity` to constants where statically known. Capacity is a **rank-1**
concept --- `xs.capacity` exists only on `array of T`. Rectangular arrays
(`2D array of T` and up) have no spare capacity: changing any dimension
rebuilds the compact payload when the new shape has elements; a
zero-product shape has no payload buffer (§2.1.7, §6.1.1). For rank 1, capacity has these
**language-level guarantees**: `capacity >= elements` always; `grow`
never decreases `capacity`; `shrink` never increases it. The exact
capacity and growth factor remain unspecified, so a program must not
assume a particular value beyond those invariants, and the compiler
remains free to choose the growth policy (§6.1.3). `capacity` after a deep
copy, a reassignment, or an rvalue binding is likewise **unspecified**
--- it may equal `elements` or any larger value.

A zero-element **owning rank-1 array** needs no element storage, and the
compiler never calls `malloc(0)`: in an owning descriptor, `capacity == 0`
means `ptr` is **null**, and any owned allocation has `capacity >= 1`.
The `[]` empty literal starts with `capacity == 0` and a null pointer.
An owning zero-element array may still have a non-null pointer when
`capacity > 0` --- for example after `shrink` drops the last element
without releasing the buffer --- but no valid element access exists.
These allocation invariants apply to owning arrays, not to non-owning
references that wrap inline or foreign storage: such a rank-1 reference
preserves the origin pointer verbatim at count zero (the runtime does
not null it), and its synthetic `capacity == count` does not describe an
owned allocation.

A rectangular array has no `capacity` field. If any extent is zero, its
`.elements` is zero and its `ptr` is **null**; the runtime checks for a
zero extent **before multiplying the extents**, so a later zero cannot
be preceded by a spurious overflow failure. No `malloc(0)` is performed.
See §4.2.5 for the C boundary.

#### 2.1.4 1-based indexing and bounds checking

Indices start at 1 (mathematical convention, `ARCHITECTURE.md §5.9`):

```lale
var numbers as array of i32 = [10, 20, 30, 40, 50]
write numbers[1]   // 10 — the first element
write numbers[5]   // 50 — the last element
```

Any **integer** type is a valid subscript: `u64` is the canonical count type
(the descriptor's element-count fields), but `u8`/`u16`/`u32`, `i8`/`i16`/
`i32`, and `i64` are accepted too, and the access widens the value to the
comparison width. `byte` is a raw octet, deliberately not a number, so it is
not a subscript type. A non-integer subscript is rejected:

```text
ERROR at program.lale:3:9: array index must have an integer type, not 'f64'
```

`.elements` and `.capacity` carry the
`<elements>` unit --- a count of elements --- and a loop counter over an array **infers that same unit
from its `to` bound** (`loop var i as u64 from 1 to xs.elements` makes `i`
a count of elements), following the ordinary rule that a binding without
a declared unit takes the unit of the value it is bound to (`lale.md` §
Unit Inference). A literal index such as `xs[3]` infers `<elements>`
from the indexing context; the index's unit does not affect the element
access.

Every access is **bounds-checked** (`ARCHITECTURE.md §5.12`). For a rank-1
array, the index must lie within `1 … xs.elements`. For a rectangular
array, each index is checked against the extent of its corresponding
dimension before the row-major address is calculated. An out-of-range
index aborts with a clear message rather than reading stray memory:

```text
ERROR at program.lale:3:10: array index out of bounds (index=6, elements=5)
```

For a rectangular array the diagnostic lists every index against every
extent, for example a `3 × 4` matrix indexed out of bounds at `m[2][5]`:

```text
ERROR at program.lale:4:12: array index out of bounds (index=[2, 5], dimensions=[3, 4])
```

Multidimensional indexing (`m[2][3]`) checks each index against its
corresponding extent; for a rectangular block, the compiler then
computes one row-major offset. For nested jagged arrays, each step loads
the next row descriptor and checks that row's own element count. The
standard loop idiom `loop var i as u64 from 1 to xs.elements` executes
zero iterations when `xs.elements == 0`, so it is safe for an empty array.

#### 2.1.5 Physical units

An array may carry a physical unit for its elements, with the same rules
as scalars (`ARCHITECTURE.md §5.13`):

```lale
var temps as array of f64 in <K> = [273.15, 300.0, 310.5]
var positions as array of f64 of 10 elements filled with 0 in <m>
```

Every element carries the array's unit through reads and writes ---
`temps[1]` has type `f64 in <K>` --- and a view (§3.5,
deferred) inherits the unit of its origin.

#### 2.1.6 Global arrays are compile-time constants

A module-level `var` must initialise to a value the compiler can fold to
a constant (`ARCHITECTURE.md §5.29`), which exists to remove
static-initialisation-order problems. For an array this means **both the
count and every element** must be constant:

- `var a as array of i32 = [10, 20, 30, 40, 50]` --- count and
  elements are literals. ✓
- `var b as array of i32 = [x, y, z, w, v]` --- the count is constant
  (five elements), but the elements are runtime values → rejected;
  move the setup into top-level code.
- `var c as array of i32 = make_ints(n)` --- neither count nor
  elements are constant → rejected.

This is the same rule scalars already follow (`var x as i32 = read()` is
rejected for the same reason), so arrays add no new exception.

A module-level rectangular array declared without an element initializer
under the zero-product rule in §2.1.11 is also valid only when every extent
is a compile-time constant. Its descriptor and shape are emitted as static
data with a null `ptr`; no payload allocation or runtime initialisation
is needed. A runtime-dependent extent at module scope remains rejected.

The constant folds into **static** data: **the whole value --- its
descriptors and every payload --- is baked into the program file**, in the
program's **static storage** --- memory that lives for the whole run ---
rather than the heap. A global `array of i32 = [10, 20, 30]` stores its
three elements statically; a global `array of text = ["alice", "bob"]`
stores the two `text` descriptors **and** the bytes of `"alice"` and `"bob"`
statically; a global `2D array of i32 = [[1, 2], [3, 4]]` stores the
descriptor and one contiguous element block statically; a global
`array of array of i32 = [[1, 2], [3, 4]]` stores the outer descriptor,
the row descriptors, and their separate buffers statically. Because a
constant's representation is fully known at compile time, **module load
performs no runtime allocation**, whatever the element type. This is a
compiler task --- folding arbitrary constant values into static data ---
not a restriction on which element types a global may use.

A module-level array may still be mutated in place, so that storage is
writable; an array that `grow`s transitions to owned heap storage
(§3.1.2). For a rectangular block, the complete block is copied; for a
jagged array, only the resized array's own descriptor and element buffer
move. Placement stays an implementation detail --- a global that is
never mutated could equally sit in read-only storage. The ownership rule
that keeps the static payloads safe when this happens --- each value
remembers whether its own buffer is static or heap-owned --- is stated
in §3.1.2.

An **imported** module-level array is shared by **reference**, like
every imported variable (`lale.md` § Module Execution Model): the
importing module neither copies nor owns it, must not free it, and sees
the exporter's mutations. A `grow` / `shrink` / reassignment through the
import changes the exporter's array; the freeze rules of §3.1.4 apply to
the importing module's code as usual. The heap is process-global, so a
`grow` that moves the payload to heap storage allocates one shared buffer
regardless of which module issues the `grow`; the exporter's descriptor
(the shared global) is updated, and the runtime owns the buffer, freeing
it at program end.

#### 2.1.7 Multidimensional arrays: contiguous blocks and jagged nesting

The rank-prefixed form --- `2D array of i32`, `3D array of f64`, and so
on --- is a **rectangular multidimensional array stored in one
contiguous block** (§2.1.12). It is not an array of row descriptors. Rank is
fixed by the type; each dimension has a runtime `count`. The buffer
holds exactly the product of the per-dimension counts in compact
row-major order, and the last index varies fastest. There is **no spare
capacity** (§2.1.7), so changing any dimension's count changes the payload: a nonzero-product
shape receives a fresh buffer with surviving elements moved to their
corresponding indices, removed elements destructed, and new slots
initialized as specified in §2.1.8; a zero-product shape has a null `ptr`
and no payload buffer. This keeps `ptr` suitable
for C APIs that expect a compact rectangular block:

```lale
var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]
write m.dimensions[1]  // 2 — rows
write m.dimensions[2]  // 3 — columns
write m.elements       // 6 — total elements
write m[2][3]          // 6

// Zero extents preserve shape even though the payload is empty.
var no_columns as 2D array of i32 of 3 by 0 elements
var no_rows as 2D array of i32 of 0 by 5 elements
write no_columns.elements             // 0
write no_columns.dimensions[1]         // 3
write no_columns.dimensions[2]         // 0
write no_columns[1].elements           // 0 — a valid empty row
// no_columns[1][1] is out of bounds: that row has no columns.
// no_rows[1] is out of bounds: that matrix has no first row.
```

A 3D array follows the same rules; the last index varies fastest:

```lale
var v as 3D array of f64 = [[[1.0, 2.0], [3.0, 4.0]], [[5.0, 6.0], [7.0, 8.0]]]
write v.dimensions[1]   // 2 — depth
write v.dimensions[2]   // 2 — rows
write v.dimensions[3]   // 2 — columns
write v.elements        // 8
write v[2][1][2]        // 6.0
```

The nested literal syntax is convenient, but every row of a
rank-prefixed rectangular array must have the same shape. A shape
mismatch is a compile-time error when statically known, otherwise a
runtime failure during construction. An empty row literal `[]` matches a
zero column extent, so `[[], [], []]` is a `3 × 0` matrix. The flattened
offset for 1-based indices `(i1, …, ir)` is computed from the per-dimension counts;
no pointer is loaded from an intermediate row. The descriptor stores one
`count_i` per dimension. The total live element count is the product of
the counts, and the buffer holds exactly that many element slots --- no
spare capacity. Before computing a product, the runtime first checks whether any extent
is zero. If so, the total element count is zero without multiplying the
other extents, `ptr` is null, and there is no payload allocation. Only
when every extent is nonzero are products and byte sizes computed, with
overflow checks before allocation or resizing.

Consequences:

- **One payload allocation.** Constructing a rectangular array
  allocates one element buffer (unless it is a compile-time constant
  in static storage). Destruction releases that buffer once; it does
  not recursively destroy row buffers because rows are not separately
  allocated values.
- **Copying is linear and contiguous.** A deep copy copies the
  complete element block. Element types that themselves own resources,
  such as `text` or `binary`, are still copied and destroyed element
  by element under the ordinary ownership rules (§3.1.2).
- **The shape is rectangular.** Each extent is recorded in the value.
  Rank-2 rows all have the same column count; rank-3 planes share the
  same row and column extents.
- **Each dimension can grow or shrink --- by reallocating.** A
  rectangular array may change any dimension's live count while
  preserving the rank. Because there is no spare capacity, a shape change
  creates a fresh compact row-major buffer (unless the new total element
  count is zero, in which case the new `ptr` is null). Elements whose
  multidimensional indices exist in both shapes are **moved** to the same
  indices in the new buffer; they are not deep-copied, and their payload
  ownership transfers with them. Elements whose indices no longer exist
  are destructed exactly once. Newly created slots are initialised under
  §2.1.8's rules. The old buffer is released after surviving elements have
  been moved and dropped elements destructed. A shape change that adds a
  slice containing zero element slots performs no element initialisation
  and does not evaluate or shape-check an initializer expression.
- **Resizing is `O(total elements)`, not `O(slice)`.** Because a
  rectangular array has no spare capacity, any shape change --- including
  growing or shrinking one dimension by one --- reallocates the entire
  compact block and moves every surviving element. For a large matrix,
  `grow dimension 1 of m by row` is `O(m.elements)`, not `O(columns)`;
  repeated one-dimension growth is therefore quadratic (§6.1.4). A hot path
  that grows a dimension repeatedly is better served by a jagged
  `array of array of T` (whose outer array grows in amortised `O(1)`) or
  by allocating the rectangular shape up front --- at the cost of losing
  the contiguous-layout guarantee.

- **Compact layout is automatic.** A reshape with a nonzero total
  element count produces a fresh buffer, so the live elements are dense
  and row-major by construction; a zero-product shape has no payload
  buffer. No in-place element rearrangement is ever required.
- **A chained index is a single checked address calculation.**
  `m[2][3]` is bounds-checked against each corresponding extent and
  then accesses the calculated element directly.
- **A partial index is an lvalue, not a view.** `m[1]` on a
  `2D array of T` designates the stored row --- an lvalue of type
  `array of T`. Writing through it (`m[1][2] = v`) mutates in place,
  while binding it (`var a as array of i32 = m[1]`) deep-copies the row
  (§3.1.2). The non-owning form is `ref to m[1]`, which points into the
  frozen payload (§3.1.4).

When genuinely unequal row sizes are useful, use the explicitly nested
form `array of array of T`:

```lale
var rows as array of array of i32 = [[1, 2, 3], [4], [5, 6]]
write rows.elements       // 3 — number of rows
write rows[1].elements    // 3 — first row's count
write rows[2][1]       // 4
```

The two forms may nest in any combination; a jagged outer array may hold
contiguous rectangular blocks of differing shapes:

```lale
var blocks as array of 2D array of i32 = [[[1, 2], [3, 4]], [[5]]]
write blocks.elements        // 2 — two blocks
write blocks[1][2][2]        // 4
write blocks[2].dimensions   // [1, 1] — the second block is 1 × 1
```

Nested arrays remain independently growable and may be jagged. They use
separate row buffers, recursive copy/destruction, and pointer
indirection. This is the opt-in representation for irregular data; it is
not the default meaning of `2D array of T`. The `inline` field remains a
separate fixed-size C-layout form (§3.2.1).

#### 2.1.8 Growth

An array grows with `grow` and shrinks with `shrink`:

```lale
grow xs by [7, 8]                      // append two elements; the value supplies the count
grow xs by 3 elements filled with 0    // append three zeros; the clause supplies the count
shrink xs by 3                          // drop the last 3 elements; count decreases by 3
```

`grow` takes either a **value** --- an array of the element type, whose
element count is the amount --- or a **uniform fill** clause. There is no
separate amount for a value: a second count would be a second source of
truth (§2.1.10), so `grow xs by 3 = [7, 8]` is not part of the language,
and no amount can be stated without a value.

`grow` and `shrink` need an **owning** binding: a reference to an array
may mutate elements but cannot resize the caller's array (§3.1.1,
§3.1.4).

`grow` and `shrink` apply to rank-1 arrays, individual jagged rows, and
selected dimensions of rectangular arrays. For a rectangular array,
the operation changes the live count of the selected dimension while
preserving the rank. It does not change the type. The spelling is
`grow dimension d of m by <value>`, `grow dimension d of m by k elements
filled with v`, and `shrink dimension d of m by k`, where `d` is a
compile-time constant in `1 .. rank`; a rank-1 array keeps
`grow m by <value>`, `grow m by k elements filled with v`, and
`shrink m by k`. A rectangular array
has no spare capacity (§2.1.7), so resizing any dimension reallocates the
entire element buffer. Surviving elements move to their corresponding
multidimensional indices in the fresh compact row-major block; elements
that fall outside the new shape are destructed exactly once, and new
slots are initialized according to the rules below.

- **The uniform clause states the amount.** In `grow xs by N elements
filled with v`, `N` is `u64 in <elements>`. A literal amount infers
  that type and unit from the `by` context --- `grow xs by 3 elements
filled with 0` means `3 as u64 in <elements>` --- the same literal
  inference as `var a as u32 = 5`. Lale has no implicit numeric
  conversion, so a `u32` variable must be widened explicitly ---
  `grow xs by (n as u64) elements filled with 0` --- exactly as for
  every other numeric operation (§2.1.3). Because the type is unsigned,
  a **negative amount cannot be expressed**: a negative literal is a
  compile-time type error, and no well-typed runtime expression can be
  negative. `grow` / `shrink` never silently reverse direction, and
  there is no runtime negative-amount failure. In the value form the
  amount is the value's element count, so no amount is written.

- **The value form supplies the new elements.** A rank-1 `grow` appends
  exactly the value's elements, because Lale requires complete
  initialisation: `grow xs by [7, 8]` appends two elements. The amount is
  the value's element count, so there is no count to state separately and
  none that can disagree with it. For rectangular growth, the value
  supplies the new block directly: it is a rank-`r` array whose extent
  along the grown dimension `d` is the added extent, and whose extent
  along every other dimension equals the array's current extent in that
  dimension. For `k == 1` the singleton extent along `d`
  may be omitted, so the value is written as a single `(r-1)`-dimensional
  slice (adding a row requires a slice of `.dimensions[2]` elements,
  adding a column a slice of `.dimensions[1]` elements, and so on). A
  statically known shape mismatch is a compile-time error. The
  zero-extent exceptions below take precedence over element copying and
  shape checking. A `grow` whose value evaluates to `nothing` is
  **skipped** in the ordinary case --- no failure is involved (Annex B).

- **Shrinking drops and destructs elements.** No initializer is needed.
  Every removed element is destructed exactly once; a `text`, `binary`,
  or nested-array element thereby releases any buffer it owns. For a
  rank-1 array or an individual jagged row, shrinking leaves that array's
  own buffer and `capacity` unchanged. For a rectangular array, shrinking
  a dimension is a shape change: surviving elements are moved to their
  corresponding indices in the new row-major block, removed elements
  are destructed, and the old block is released. If the new shape has a
  zero extent, its `ptr` is null and no payload block is retained.

- `grow` may reallocate a rank-1 buffer; rectangular resizing always
  replaces the buffer when the shape changes. Surviving elements are
  **moved**, not deep-copied: their element representations are relocated
  without running their destructors, so payloads they own (nested buffers,
  `text`, `binary`) transfer to the destination slots rather than being
  copied or freed. Elements dropped by a shrink are destructed exactly
  once, as specified above. The old block is released only after all
  surviving elements have been safely transferred.

- `grow xs by []` and `shrink xs by 0` are **no-ops**. A uniform clause
  whose amount is zero only at run time is a no-op as well: the value is
  not evaluated. A **statically** zero amount in the uniform form
  (`grow xs by 0 elements filled with v`) is a compile error --- there is
  no element to fill, so the initialiser can never run:

  ```text
  ERROR at program.lale:4:5: nothing to fill: a statically zero `grow` adds
  no element, so `filled with` can never run; remove the resize or supply a
  nonzero count (§2.1.8)
  ```

  The value form stays a no-op because there the amount _is_ the value's
  element count, and `[]` spells an empty value rather than a fill that
  cannot run.

- For a rank-1 array or jagged row, `shrink xs by n` with `n` greater
  than `xs.elements` is a **failure** (it never silently underflows the
  stored `count`). For a rectangular array, the amount is checked against
  the selected dimension's extent, not the total `.elements` value; a
  shrink larger than that extent is a failure.

- **Zero extents in rectangular arrays.** If a dimension resize adds a
  slice whose element count is zero because another extent is zero, the
  operation changes the shape only: it does no element copies or
  destruction, allocates no payload buffer, and does not evaluate or
  shape-check a uniform clause's value. This is the one place where a
  fill whose result can never be used is accepted: the declaration rule
  (§2.1.2) rejects a statically zero extent, because a declaration exists
  to initialise, whereas a resize exists to change the shape and stands
  alone. In the **value** form the value is already evaluated, because its
  shape _is_ the amount, so an empty-shaped value is the natural spelling.
  If a resize changes a zero-element rectangular array into a non-empty
  array, the newly added slice must be supplied by a value or a uniform
  fill: Lale 1.0.0 has no built-in default element value, and the supplied
  value is checked against the newly added slice. Because extents are
  runtime values, a resize that adds a non-empty slice to a zero-element
  rectangular array is a runtime failure when the value's shape does not
  match; if the compiler can prove the mismatch from static shape
  information, it may diagnose it at compile time. The failure occurs
  before the target is modified.

  The zero-extent cases override the ordinary evaluation order below. This
  exception does not change ordinary initialisation for resizes that add a
  non-empty slice to a non-empty rectangular array.

- **Evaluation order (normative).** For an ordinary rank-1 value-form
  `grow xs by v` --- that is, not one of the zero-extent rectangular cases
  above --- (1) evaluate `v` exactly once; (2) if `v` evaluates to
  `nothing`, the grow is **skipped**; (3) if the value has no elements,
  the grow is a **no-op**; (4) otherwise the buffer may be (re)allocated,
  and the new `count` / buffer is committed last. There is no count to
  compare against: the value is the count. A failure at any step aborts
  and leaves the **target array** `xs` unchanged (never corrupted); side
  effects performed while evaluating `v` are not undone.

  For the uniform clause `grow xs by n elements filled with v`:
  (1) evaluate `n` exactly once; (2) if `n` is zero at run time, the grow
  is a **no-op** and `v` is **not** evaluated; (3) otherwise evaluate `v`
  exactly once and replicate it, deep-copying per element when the element
  type owns a buffer; (4) only after steps 1--3 succeed may the buffer be
  (re)allocated, and the new `count` / buffer is committed last. A
  statically zero `n` is a compile error (§2.1.2).

  A rectangular resize follows the same shape, with the added extent taken
  from the value's shape in the value form and from `n` in the clause
  form. The zero-extent rule above overrides both: when the added block
  has zero element slots, a clause value is not evaluated and the shape
  changes only.

  A rank-1 `shrink xs by n` evaluates `n` once, then checks
  `n ≤ xs.elements`, then destructs the dropped elements and lowers
  `count`. A rectangular shrink evaluates `n` once and checks it against
  the selected dimension's extent; its shape-change and commit rules are
  those above, including zero-extent cases.

- An **allocation failure** (out of memory) is a **failure**. This
  includes initial allocation (a literal or positive-count `fill`), a
  `copy` return or deep copy, a rank-1 `grow` that needs a new buffer,
  and any rectangular shape-changing `grow` or `shrink` whose new shape
  has a nonzero element count. Rank-1 `shrink` does not allocate; a
  rectangular resize whose new shape has a zero extent does not allocate
  a payload buffer. See Annex B for the failure rules.

- **A failure is fatal.** A failure **aborts** the program with a
  clear message, and the target array is left unchanged up to the
  abort (never corrupted). 1.0.0 has no annotation that tolerates a
  failure; recoverable failure (`may fail`) is deferred (Annex B,
  §6.2).

- Growing a **nested** array (`grow rows[1] by [x]`) follows the
  same rules for the inner array and leaves the outer array untouched,
  because each inner array owns its own buffer (§2.1.7).

- An indexed expression used as a **mutation target** ---
  `grow rows[1] by [x]` or `rows[1] = row` --- designates the **stored**
  element, never a temporary copy produced by an ordinary read
  (§8.1.2).

- An **array-valued struct field** is a mutation target like any
  owning binding: `grow s.items by [x]` and `s.items[1] = v` operate on
  the field's stored array, subject to the same freeze rule (§3.1.4,
  §3.5.5).

- For the **value** form there is no count to mismatch: the amount is the
  value's element count, and rectangular growth validates the value's
  shape against the selected slice. Only the uniform clause relates a
  written amount to the values produced, and there the clause is
  authoritative.

- If a deep copy must allocate several buffers (for a nested array)
  and an allocation fails partway, the buffers already allocated for
  the copy are released **before** the program aborts --- cleanup
  itself must never double-free or leak.

#### 2.1.9 The type notation: `array of T`

The array type is written **`array of T`**. The bracketed forms no
longer spell a _type_ --- `i32[5]` and `[i32]` are not ways to write it
--- while brackets keep their value roles: **indexing** (`xs[i]`) and
**value literals** (`[1, 2, 3]`, with `[]` the empty literal). A _type_ therefore contains no brackets, and a
_value_ still does. (`array of` is one two-word constructor, like
`pointer to` and `vec2 of`, so a chain such as `ref of array of i32`
nests right by construction and needs no associativity rule.)

`of` is part of a **two-word constructor**, like `pointer to`:
`array of`, `ref of`, and `view of` each take a **type** as their
argument, so chains nest right by construction (`ref of array of i32`
is `ref of (array of i32)`) and need no associativity rule. This keeps
_storage composition_ separate from _physical dimensions_ (`in <unit>`)
and keeps brackets out of the type grammar. The specialised `vec2 of T`,
`vec3 of T`, `vec4 of T`, and built-in matrix types are replaced by the
array representation and array-aware operations (§3.7).

The spelling was chosen because `array of T` reads as English where
`[]` in a type position is jargon, and because Ada and Pascal already
spell arrays this way. Array, reference, and view types use the same
`X of T` constructor pattern; vector- and matrix-specific type
constructors are removed by §3.7. It costs verbosity: a declaration
that states its extents, such as `2D array of i32 of 5 by 3 elements`,
is about nine tokens. The same extent clause also makes zero-product
rectangular shapes explicit and safe to declare without an element
initializer (§2.1.11).

#### 2.1.10 The count is a value

The element count belongs to the **value**, not to the type.
`array of i32` says nothing about how many elements there are; the
initialiser does (§2.1.2) --- or, where no value exists, the declaration's
extent clause (§2.1.11) --- and `.elements` reads it back (§2.1.3).

That keeps one source of truth: there is no count in the type to keep in
step with the count in the value, so the two cannot contradict each
other. The empty literal is the same rule at zero ---
`var e as array of i32 = []` has `.elements == 0`, taken from the
explicit empty literal, with no extent clause written.

Nothing is being converted: a count is a value, not a type, so taking it
from the initialiser is consistent with Lale's "no implicit conversions"
rule.

#### 2.1.11 Where no value can supply the count or shape

Some constructs cannot derive their count or shape from a list of
values, so they state it explicitly:

| Construct                                   | Element values? | Why the count or shape is explicit                                   |
| ------------------------------------------- | --------------- | -------------------------------------------------------------------- |
| `of 10 elements filled with 0`              | yes (uniform)   | a uniform value says nothing about _how many_                        |
| `unsafe decl b as array of T of n elements` | no              | uninitialised storage is requested explicitly                        |
| `var m as 2D array of T of 0 by 5 elements` | no; zero slots  | the zero-product shape is complete and needs no element initialisers |
| `inline array of T of n elements`           | no              | the count is the C array dimension (§3.2.1)                          |
| `returns ref of array of i32 of n elements` | no              | the count is bound to a runtime parameter (§3.3.2)                   |

The clause uses bytes for `binary` and chars for `text`:
`returns ref of binary of n bytes` and `returns ref of text of n chars`
(see §3.3.2).

The rule is that the count goes wherever the value can carry it: into
the value when that value is a **list**, and otherwise into the
declaration, after the type, as an **extent clause**. A safe declaration
may omit an element initialiser only when the product of the stated
extents is zero: there are no element slots left uninitialised. If the
product is nonzero, the ordinary complete-initialisation rule still
applies; absent an initialiser, such storage requires `unsafe decl`. The
clause reads
`of N elements` --- a **noun phrase**, so it is unambiguously a count
--- and more than one dimension reads `of 5 by 3 elements` (§2.1.12). An
extent may be a runtime expression (`of n elements`), and `elements` is
a suffix word, so it needs a word boundary (`elementsX` stays a different
identifier). Lale has no reserved words, so `array`, `of`, `elements`,
`by`, and `filled` remain ordinary identifiers.

A uniform fill adds its value to that same clause: `of 10 elements
filled with 0`. The second `of` cannot be confused with the type's `of`,
because in a type `of` is always preceded by a kind keyword (`array`,
`vec2`, `ref`, …), never by a plain type name.

For a rectangular declaration with zero total elements, the explicit
extent clause itself supplies the complete value shape, for example
`var m as 2D array of i32 of 0 by 5 elements`. No `unsafe` is needed,
because there are no element slots to initialise. The same declaration
form with a nonzero product still requires an initializer or `unsafe
decl`.

Rejected spellings, and why: `count 5` (`array of i32 count 5`) reads
unnaturally; `10 times 0` reads as multiplication, and `fill 10 times
with 0` as _repeat the fill_. A count-less fill --- `of elements filled
with 0` --- is not kept either: a fill without a count cannot know how
many elements to create, and reading the count from somewhere else would
be a second source of truth.

#### 2.1.12 The rank prefix and nested array types

Rectangular multidimensional arrays are written with a **rank prefix**
on the type: `2D array of i32`, `3D array of i32`, and so on. Rank 1 is
the default and has no prefix. Rank is fixed by the type; the number of
live elements in each dimension is a runtime property. A rank-prefixed
array stores one contiguous block of exactly the product of its
dimension counts in compact row-major order. This dense live layout is
the representation exposed through `ptr` for C interoperability; there
is no spare capacity (§2.1.3, §6.1.1).

The nested spelling `array of array of T` is **allowed and has different
semantics**: it is a jagged array whose rows are independent dynamic
arrays. Use it when rows genuinely need different counts. Do not treat
it as shorthand for `2D array of T`; the two forms have distinct storage
and shape guarantees (§2.1.7). For a rectangular array, rank remains fixed
while dimension counts may change --- each resize reallocates the buffer
(§2.1.7).

A reference or view is not an array element type in 1.0.0, and this is
**transitive**: an array element type may not contain a `ref` or `view`,
even through a struct field. `array of ref of text` would copy reference
descriptors shallowly, so an array copy would alias referenced data ---
contrary to the deep-copy rule --- and `array of Holder` with a
`ref`-valued field has the same problem. A single struct with a `ref`
field remains allowed (§3.1.4); only _collections_ of reference or view
values are excluded. The restriction is independent of the permission to nest
owning array types. The workarounds and the 3.0.0 deferral are recorded
in §8.1.2.

The rank is checked against the value where one is present --- a rank-1
declaration whose initialiser is two-dimensional is an error --- and
where the declaration states extents as well, the number of extents must
equal the rank. For a rectangular array, every nested row/plane in the
initialiser must match the declared shape:

```lale
array of i32 of 5 elements         // ✅ rank 1, one extent
2D array of i32 of 5 by 3 elements // ✅ rank 2, two extents
2D array of i32 of 5 elements      // ❌ rank 2, one extent
array of i32 of 5 by 3 elements    // ❌ rank 1, two extents
```

The prefix cannot be dropped: the rank must be expressible **without
extents** --- in a parameter, a return type, a `ref of …`, or a
non-`inline` struct field --- and there the extents are not available.
The cost is a mild redundancy, since `2D` and the extent count say the
same thing, accepted for teachability: the writer never has to decide
_when_ to write the prefix, and a mismatch is a compile error. A
zero-product rectangular shape can be declared safely without an
initializer, for example `var m as 2D array of i32 of 0 by 5 elements`;
there are no element slots to initialise.

The extent separator is `by` (`of 5 by 3 elements`, "a 5 by 3 grid").
`5x3` cannot be used: ASCII `x` is not an operator in Lale, and `×`
(U+00D7) is excluded from the grammar (`ARCHITECTURE.md §5.21`). The
glued form `2Di32` / `3Df64` is rejected as well --- the rank prefix, `array`, `of`, and element type remain separate parts
of the type spelling.

#### 2.1.13 Element count and shape properties

The source-level property for the total number of array elements is
**`.elements`**. The ABI descriptor still uses the field name `count` for
a rank-1 array and `count_i` for each rectangular extent; those are
internal layout names, not source-level property names. Diagnostics use
`elements` when reporting the total count, for example
`array index out of bounds (index=6, elements=5)` (§2.1.4).

- **`.elements`** is a read-only property carrying the `<elements>` unit.
  For rank 1 it reads the descriptor's `count` field; for rectangular
  arrays it is the product of the per-dimension counts. For a jagged
  nested array it is the number of elements in that particular array
  value (for the outer value, the number of rows, not the recursively
  flattened leaf count).
- **`.dimensions`** returns an independent rank-1 array of the current
  dimension sizes (`u64 in <elements>`). Rectangular arrays return one
  entry per rank; a partial index returns the remaining dimensions. A
  rank-1 array returns `[n]`. For jagged nesting it reports only that
  array value's own extent and does not flatten row shapes.
- `text` and `binary` keep their own fields --- `t.chars` / `t.bytes`
  and `b.bytes` --- because their element unit is a code point or a
  byte, not an array element; there is no `.elements` property on them.
- `size of` is a **runtime** operator returning `u64 in <bytes>`. It
  reports the number of bytes occupied by the value's **contents** ---
  for an array or an array view, `.elements × sizeof(T)`; for `text` and
  a text view, `.bytes` (the encoded UTF-8 byte length, not a code-point
  count); for `binary` and a binary view, `.bytes` ---
  not the descriptor. For a scalar, struct, or enum it is the
  value's layout size; for a pointer it is the target **ABI**'s pointer
  size --- an ABI (Application Binary Interface) is the exact byte
  layout and calling rules that two separately compiled pieces of code
  agree on --- which is 8 bytes on the 64-bit platforms Lale 1.0.0
  targets, generalised by `usize` / `isize` in 2.0.0 (§6.2); for a
  reference it is the content size of the value it refers to (for an
  array reference, `.elements × sizeof(T)`; for a `text` / `binary`
  reference, `.bytes`). It is a **shallow** size:
  the payloads of nested heap buffers are not included. A compiler may
  fold it to a constant where the size is statically known, but there is
  no separate compile-time-only form. `#size of` becomes `size of`; this
  is a semantic change for `text` / `binary` (which previously reported
  the descriptor rather than the content) and makes the operator
  runtime for a dynamic array (§4.2.14).

`#type of` and `#unit of` remain compile-time operators. These property
and operator changes are part of this design; the wording and operator
changes land with the array implementation (§4.2.14).

## 3. Rules

### 3.1 Value semantics and ownership

#### 3.1.1 Copy by default

A dynamic array **owns** its buffer --- it is responsible for freeing
that memory --- and has **value semantics**: assigning or passing one by
value produces an independent **deep copy** (the elements themselves are
duplicated, not just the small descriptor), so one variable can never
silently change another through a shared underlying buffer
(`ARCHITECTURE.md §5.14d`).

```lale
var a as array of i32 = [1, 2, 3]
var b as array of i32 = a   // deep copy — b owns its own [1, 2, 3]
b[1] = 99                   // a is unchanged
```

Because the buffer is heap-allocated by default and the copy is `O(n)`,
the compiler warns once, at the function definition, when an array
parameter may be copied at every call. Every parameter is by value
(LDP-0012), and `copy` is a **copy-acknowledgement annotation**, not a
pass mode: it has the same semantics as an unannotated parameter and
silences the warning. To avoid the copy, declare the parameter as a
reference type and pass `ref to x` at the call site (§3.1.4):

| Parameter form                       | Meaning                                                                    |
| ------------------------------------ | -------------------------------------------------------------------------- |
| `xs as array of i32`                 | by value --- rvalue moves, lvalue copies; the warning fires                |
| `copy xs as array of i32`            | by-value annotation --- acknowledges the copy and silences the warning     |
| `xs as ref of array of i32`          | reference value --- no copy, writable through the reference                |
| `xs as readonly ref of array of i32` | read-only reference value --- no copy, writes through the holder forbidden |

```lale
fn total(xs as array of i32) returns i32        // copy: warns (O(n) per call)
fn total(copy xs as array of i32) returns i32   // explicit copy annotation: no warning
fn total(xs as ref of array of i32) returns i32 // reference value: no copy, no warning
```

A parameter whose type is `ref of array of i32` receives a reference
value that addresses the caller's array. It can **mutate elements** of the caller's
array, but it can **not resize** it: a `grow` or `shrink` needs an owning
binding (§8.1.2). Resizing through a reference is excluded because it
could invalidate another reference or view the caller holds, across a
call the compiler cannot analyse. The exclusion covers **every** array
reachable through the reference, including an array-valued element or
struct field: inside the callee, `grow rows[1] by 2` or
`grow s.items by 2` is a compile error when `m` / `s` is a
`ref of array` parameter, because it could invalidate a caller's
reference to that inner array. Replacing an element or field that owns
its own buffer, directly or through a struct field --- a jagged nested
array (`rows[1] = row`), a `text` (`xs[i] = "new"`), or a `binary` --- is
likewise a compile error: it is an element-level rebinding that would
invalidate a caller's reference to that element. A by-value parameter
(annotated `copy` or not) can neither mutate the caller's value nor
resize it. A **`readonly ref`** (§3.1.4) is the cheap, write-forbidding
counterpart.

A reference to an array never permits **whole-origin replacement**: it
grants element mutation only --- no resize, no replacing an owned-buffer
element, and no whole-array assignment through the reference. The reference
variable itself may be rebound to another origin (`r2 = r1`), which
changes only the local reference value (§3.1.4).

Because a reference to an array cannot grow the caller's array, the
sanctioned accumulation idiom is **return-and-reassign**:
`xs = append_one(xs)`, where `append_one(xs as array of i32)` copies its
parameter and returns a new, larger array. Each call is an `O(n)` deep
copy, so `n` appends are `O(n²)` until a resizing capability on a
reference (deferred, §8.1.1) or a later copy-elision optimisation lands
(§6.1.4).

**Array equality is deep, like assignment.** `a == b` compares the
counts, then the elements pairwise; `a != b` is its negation. It costs
`O(n)`, exactly as the `O(n)` deep copy of `a = b` does, so the two
operators are consistent: value semantics make both proportional to the
count. Elements are compared with their own `==` --- a nested array
compares deeply, a `text` element compares as `text`, and a float
element follows the ordinary float rule, `NaN` behaviour included. That
is the majority choice (Swift, Rust, and Julia propagate `NaN != NaN`);
Java's `Arrays.equals` and C#'s `Double.Equals` instead provide a
**total** comparison in which `NaN` equals `NaN`. A total,
`isequal`-style operation is conceivable as a later addition, but this
document promises nothing and `==` would not change. If the element type
has no `==`, the array comparison is rejected.

**Arrays inside structs.** A non-`inline` `array of T` field is an
ordinary owning value: copying or assigning the struct deep-copies the
array, and the struct's scope exit frees it. The copy cost is `O(n)` per
array field, exactly as for a bare array. An `inline` field is the
opposite --- its bytes are part of the struct, so a struct copy copies
them inline and there is no allocation (§3.2.1).

#### 3.1.2 Normative ownership and lifetime rules

These rules are the source of truth for both the **interpreter** (the
backend that runs the program's internal form directly) and the (future)
**AOT** compiler (Ahead-Of-Time: one that translates the program to
native machine code before it runs). An AOT backend cannot hide an
ownership mistake the way the interpreter's leak detector can.

| Operation                                                   | Copy or move?                                     | Who allocates the buffer                   | Who frees it, and when                                                                                              |
| ----------------------------------------------------------- | ------------------------------------------------- | ------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- |
| Initialise from a literal                                   | ---                                               | the compiler                               | the compiler, at scope exit                                                                                         |
| Assign one array to another (`a = b`)                       | deep copy                                         | the compiler (for `a`)                     | the compiler, at `a`'s scope exit; `b` is untouched                                                                 |
| Pass an array by value (no pass mode; LDP-0012)             | deep copy                                         | the compiler (for the parameter)           | the compiler, when the callee's frame is reclaimed                                                                  |
| Pass a `ref of array` value as a parameter                  | descriptor copy                                   | ---                                        | never (the reference refers to the caller's storage)                                                                |
| Return an array (`return a`)                                | transfer, or heap copy if stack/static            | the compiler (for the copy)                | heap buffer → moves to the caller; a stack-lowered or static buffer → a heap copy is made, owned by the caller      |
| Bind a call result (`var a as array of i32 = f()`)          | move (rvalue)                                     | the compiler (the result is already owned) | the compiler, at `a`'s scope exit; no temporary is left to release                                                  |
| Reassign an owned array (`a = b`, `a` non-empty)            | deep copy                                         | the compiler (for the new `a`)             | `a`'s **old** buffer is released as part of the assignment, then `a` holds the copy                                 |
| Grow a rank-1 array (`grow a by n`)                         | existing elements moved only if it reallocates    | the compiler, if a new buffer is needed    | when the grow commits, the old buffer is released; a failed grow frees the new buffer and keeps the old one         |
| Shrink a rank-1 array (`shrink a by n`)                     | no element move                                   | ---                                        | the dropped elements are destructed (freeing any buffers they own); the array's buffer and `capacity` are unchanged |
| Grow a rectangular array (`grow dimension d of m by k`)     | surviving elements moved to the new compact block | the compiler (a fresh buffer)              | the old block is released after surviving elements are moved and dropped elements are destructed                    |
| Shrink a rectangular array (`shrink dimension d of m by k`) | surviving elements moved to the new compact block | the compiler (a fresh buffer)              | the old block is released after surviving elements are moved and dropped elements are destructed                    |
| Leave a scope                                               | ---                                               | ---                                        | every live local array is freed, in reverse order of creation, exactly once                                         |
| Receive a C buffer                                          | per FFI modifier                                  | foreign side (original); Lale (copy)       | the program, via the library's deallocator; **never Lale** for the original (see note)                              |

Notes:

- **Return: transfer, or a heap copy.** A returned array cannot be
  freed by the callee (it would be lost). If its buffer is on the
  **heap**, ownership moves to the caller **without copying the heap
  payload**. If the buffer was placed on the **stack** by the
  count-never-changes lowering (§6.1.3), it cannot outlive the frame, so
  the return
  **materialises a heap copy**. If the buffer is a module-level
  array's **static** storage (§2.1.6), returning it also **materialises
  a heap copy** --- static storage must never be handed to the heap
  deallocator --- and the global binding is **never moved-from**.
  Either way the caller receives an owned, heap-backed array --- the
  only form that can outlive the callee.
- **Growth and static storage.** A module-level array that `grow`s
  copies its elements from static storage into a new heap buffer; the
  static storage is never freed (see the static-storage bullet below).
- **Moved-from.** After an ownership transfer (such as `return a`),
  the source `a` is **moved-from**: it must not be read, and scope
  cleanup must not free it. Reading it is a **compile error** (a
  definite-assignment-style linear pass, §8.1.2). Reinitialising it
  makes it usable again. (Move semantics for transfer coexist with
  deep-copy assignment: ordinary `a = b` still copies.)
- **Freeing the received value.** The caller owns the received array
  and frees it at its own scope exit --- or immediately if it
  reassigns the variable that holds it. A returned value used directly
  as an expression (an rvalue) is released at the end of the statement
  it appears in, unless it is bound to a variable --- binding moves it
  (see below).
- **Binding a call result --- rvalue moves, lvalue copies.**
  `var a as array of i32 = f()` binds an **rvalue** (a temporary value
  with no name --- a call result, a conditional expression, or another
  temporary), so the temporary is **moved** into `a`: one allocation,
  without copying the heap payload, and nothing left to release. Binding
  an **lvalue** (a named place --- a variable, an element, a field) still
  copies:
  `var a as array of i32 = b` deep-copies `b`, and
  `var a as array of i32 = m[1]` copies the stored row. A literal is
  constructed directly in `a`. This is the ordinary value-semantics
  rule and matches the move already performed on `return`; allocation
  counts are therefore deterministic.
- **Passing by value --- rvalue moves, lvalue copies.** Passing an
  array argument to a by-value parameter (all parameters are by value;
  LDP-0012) follows the same rule as binding: an **rvalue** argument ---
  a call result, a `copy of …` expression, or another temporary --- is
  **moved** (one allocation, without copying the heap payload), while an
  **lvalue** argument (a variable, element, or field) is deep-copied. This
  is what makes
  `sum(copy of s.values)` a single copy: `copy of s.values` produces a
  temporary, and the temporary moves into the parameter. The compiler
  warns when an explicit `copy of` is **redundant** --- for example
  `copy of` an owning value that is then bound to a variable and
  passed by value --- so an avoidable second copy is visible rather
  than silent.
- **Reassignment order.** For `a = b`, the compiler evaluates the copy
  of `b` first, releases `a`'s old buffer, then stores the copy. This
  makes `a = a` safe.
- **Reassignment --- rvalue moves, lvalue copies.** `a = b` with an
  **lvalue** `b` deep-copies (the "Reassignment order" rule above);
  `a = f()` with an **rvalue** `f()` **moves** the call's result into
  `a` --- without copying the heap payload, and `a`'s old buffer is
  released --- symmetric with binding (§above). This keeps the accumulation
  idiom
  `xs = append_one(xs)` at one copy per call, not two (§3.1.1).
- **Reference duration.** A reference value refers to the origin's
  storage only for the duration of the call; the callee must not retain
  it afterwards (the per-function escape rule, `ARCHITECTURE.md §5.14`).
  A `ref of array` may mutate non-replacing elements but may not `grow` /
  `shrink` or replace an element or field that owns its own buffer
  (§3.1.1, §3.1.4). A storage reference may write the origin slot and its
  projections for the duration of the call; the origin is not frozen.
- **A foreign buffer is never freed by Lale.** For `ref` /
  `readonly ref`, the program releases the original with the library's
  own function; for `copy`, Lale owns and auto-frees its **copy**,
  while the original stays with the foreign side that retained it ---
  the program must not free it (§3.3.2).
- **Static storage is not heap memory, and each payload remembers
  which it is.** When the compiler places a buffer in **static
  storage** --- a module-level array (§2.1.6) --- that storage must
  **never** be handed to the heap deallocator; it is released, if at
  all, only with the program's data segment. Because a global's
  initialiser is a compile-time constant, its **payloads are static
  too**: a jagged nested array's row buffers, and the bytes of a
  `text` / `binary`, are baked into the program file --- they are not
  heap allocations. The rule that keeps this safe under later mutation
  is that **each owning value records its buffer's ownership** ---
  heap-owned (freed by its destructor) or **non-heap** (never freed by
  the destructor: static storage or a stack-lowered buffer) --- as
  **out-of-band runtime metadata**, _not_ as a field of the array
  descriptor (§6.1.1): the descriptor stays `{ ptr, rank, count, capacity }`,
  and the ownership marker travels alongside the value in the compiler's
  and runtime's internal representation. The interpreter already does
  this --- a literal string is a `Value::String`, a heap buffer a
  `Value::Pointer` --- and the AOT backend keeps the same distinction
  in its own metadata. A stack-lowered buffer (§6.1.3) is one _non-heap_
  case: it is an **optimisation** of a local's constant-count buffer,
  not a third semantic ownership state. Its scoped lifetime is
  guaranteed separately --- the lowering applies only when the data
  pointer does not escape the frame (§6.1.3), and returning such an
  array materialises a heap copy --- so the metadata needs only the
  two states, _free it_ (heap) or _do not free it_ (everything else).
  A `grow` that moves the outer buffer to the heap copies the element
  descriptors verbatim, so each element keeps its own provenance;
  recursive destruction frees only heap-owned payloads. This is the
  same distinction `text` / `binary` already need between literal
  bytes (static) and bytes produced at runtime (heap). An array (or
  one of its inner arrays) that later needs a different buffer first
  **transitions to owned heap storage** and is an ordinary owned array
  from then on. Where the bytes live stays an implementation detail;
  these ownership consequences are the observable part.
- **Optional arrays.** An optional array is `nothing` or one owned
  descriptor. A present payload follows the ordinary rules above: binding
  or assigning from an **lvalue** deep-copies (the copy is independent),
  an **rvalue** --- a literal, a call result, or an owning array returned
  through an optional result --- is moved, and by-value parameter passing
  follows the same lvalue-copies / rvalue-moves rule. Reassignment releases
  the previous payload after the new value is ready, so `a = b` is safe
  when `a` is present; `a = nothing` releases the payload and leaves the
  optional absent. Destruction frees only a present payload. `value of`
  follows the same rule: a stored optional is deep-copied, an rvalue
  optional is unwrapped by move. A storage reference may target an
  optional (`ref of array of T?` is accepted, §3.1.4): it addresses the
  optional slot, so its current presence and payload are observable and
  assignment follows the wrap rule.
- **Enum variant payloads.** A variant payload is an ordinary field for these
  rules: an array-typed payload --- or a struct payload that contains an array
  --- is deep-copied when a variant value is bound or assigned, moves with the
  variant on transfer, and is destroyed exactly once with it.

#### 3.1.3 Local vs global lifetime

A local array lives until the end of the function that created it; a
module-level array lives until the program ends. Deep copies make this
simple: because `a = b` copies, `b` must stay valid only until the end
of its own scope --- the copy in `a` is independent and survives `b`.
Destruction is "reverse order of creation, exactly once" (§3.1.2). An
owning cycle is impossible by construction: a type that contains itself
by value is an infinitely-sized type and is rejected, and the non-owning
indirections (`ref`, `pointer`) own nothing, so there is no owning cycle
to destruct.

#### 3.1.4 The reference type: `ref of T`, `ref to x`, `readonly`

A **reference** is Lale's non-owning typed value that _points at_ a value
someone else owns. It owns nothing, copies no data on creation, and the
compiler never frees its target. References are the 1.0.0 half of
non-owning access (§3.2.2, §3.5.3); the _ranged_ **view** is deferred
(§3.5).

There are two representations, chosen by the target type:

- **Count-carrying targets (`array of T`, `text`, `binary`).** A reference
  carries a **copy of the target's descriptor** but owns nothing. For a
  rank-1 array that descriptor is `{ ptr, rank, count, capacity }`; for a
  rectangular array it is `{ ptr, rank, count_1, …, count_r }` (no
  capacity, §6.1.1); for `text` it is `{ ptr, bytes, chars }`; for `binary`
  it is `{ ptr, bytes }`. References to `text`, `binary`, and rectangular
  arrays have no `capacity`.
- **All other value types (scalars, `pointer`, `struct`, `enum`, `T?`,
  `lexicon`).** A **storage reference** holds the address of the origin's
  storage slot. It is 8 bytes on the 64-bit hosts. Reads and writes
  through the reference reach the origin slot, and the owner's reassignment
  of that slot is visible through the reference. `lexicon` uses this
  representation: the reference addresses the fixed-size lexicon
  descriptor, so content mutation reallocates the internal buffers inside
  the descriptor without moving the descriptor.

**The type.** A reference is written `ref of T`, with the **source
type** after `of` --- the same constructor-family form as `array of T`
and `view of T` --- and, like `array of`, it contains no brackets
(§2.1.9):

```text
ref of array of i32   // a reference to an i32 array
ref of f64            // a storage reference to a scalar
ref of Sample         // a storage reference to a struct
ref of lexicon of text to i64  // a storage reference to a lexicon
```

The source type after `of` may be **any value type** --- numeric,
`bool`, `byte`, `char`, `pointer`, `text`, `binary`, arrays, structs,
enums, optionals, and lexicons. The exclusions are `void`, another
reference (`ref of ref of T` is rejected), and a view (`ref of view of T`
is rejected); the grammar's right-nesting rule makes `ref of ref of T`
unambiguous and the diagnostic names the fix. This generalisation is the
LDP-0012 Option B decision; the earlier count-carrying-only restriction
is superseded.

An **optional target** is allowed: `ref of i32?`, `ref of Sample?`, and
`ref of array of T?` are storage references to the optional slot. The
reference sees the optional's current presence and payload; `value at r`
yields the optional and `value at r = v` writes it under the ordinary
assignment-wrap rule (§2.1.2). The former restriction on optional array
references is removed.

**The value.** A reference to a value that Lale already owns is created
with `ref to`, the analogue of `pointer to`:

```lale
var xs as array of i32 = [1, 2, 3]
var r as ref of array of i32 = ref to xs   // no copy; r points at xs itself
write r[2]                                 // reads xs[2] through the reference

var s as text = "abc"
var rs as ref of text = ref to s           // the same form works for text and binary

var n as i32 = 7
var rn as ref of i32 = ref to n            // a storage reference
write value at rn                          // 7
value at rn = 9                            // writes n through the reference
```

Reading an `inline` field (§3.2.2) or binding an FFI `ref` return (§3.3.2)
**produces** a reference without `ref to`; `ref to` is the explicit form
for an owning value. `ref to m[i]` on a rectangular array creates a
**direct** reference into the frozen payload --- there is no row
descriptor to follow --- and a rank-1 result reports the synthetic
`capacity == count` (§3.5.3).

`ref to` requires an **addressable, stable storage location**: a
variable, a stored field, an array element, or a stored array subobject
(`m[i]`) are valid origins. An **rvalue** --- a function result, an
array literal, or any temporary --- is rejected, because the temporary is
released at the end of the expression and the reference would dangle.
This is a semantic rule, not a syntactic one: the grammar parses
`ref to <expression>`, and the analyser rejects an expression that does
not designate stored storage. A **literal** (`text`, `binary`) has static
storage but immutable bytes, so `ref to "literal"` yields a
`readonly ref of text` (or `readonly ref of binary`); assigning it to a
writable `ref of text` is a compile error. A mutable text/binary
reference requires a variable or another addressable stored value.

**`ref` is a type, not a parameter pass mode.** There is no `ref`
parameter modifier (LDP-0012). `fn f(xs as ref of array of i32)` is a
by-value parameter whose type is a reference: the call site writes
`f(ref to xs)` explicitly. `fn g(xs as ref of i32)` accepts a storage
reference; `g(ref to n)` may change `n` through `value at xs = v`.
An owning value is not implicitly converted to a reference.

**Operations through a reference.** Every reference supports
`value at r` (read the target) and, unless `readonly`, `value at r = v`
(write the target):

- For a **storage reference** (scalar, `pointer`, struct, enum, optional,
  lexicon), `value at r = v` writes the origin's slot. Member access and
  indexing project through the reference as lvalues: `r.field = v` writes
  the origin struct's field; `r[i] = v` writes the origin array element.
  For a struct/enum, whole-value assignment replaces the origin value;
  for an optional, assignment follows the wrap rule; for a **lexicon**,
  the key operations of LDP-0005 (`k in r = v`, `remove k from r`, `k in r`,
  `k in r exists`, `r.elements`, `loop over r with …`) operate on the
  origin lexicon through the reference, while whole-lexicon replacement
  through the reference (`value at r = other`) is rejected; the owner's
  reassignment of the lexicon variable updates the same descriptor slot
  and is visible through the reference.
- For a **count-carrying reference** (array, `text`, `binary`), the
  descriptor operations (`r[i]`, `r.elements`, `.bytes`, `.chars`,
  `.capacity`, `size of`, `write`) work as before; element writes and
  in-buffer text/binary writes are allowed; `grow`, `shrink`, whole-origin
  replacement, and replacing an owned-buffer element remain compile
  errors (§3.1.1, §8.1.2). `value at r` reads a snapshot copy of the
  origin (`O(n)`), and `value at r = v` is rejected for a count-carrying
  target because it would replace the whole origin.
- A `readonly ref` permits reads, including `value at r` and projection
  reads, and rejects every write through the reference (`value at r = v`,
  member/index writes, `grow`/`shrink`, lexicon mutation). The origin may
  still change through its owner or another writable reference.

**`copy of x` --- the reverse of `ref to x`.** Neither direction is
implicit. `ref to x` makes a reference from an owning value; `copy of x`
makes an **owned copy** from a reference (or from an owning value --- an
explicit deep copy). The two are mirror images: `ref to` points _at_ a
value without owning it, `copy of` copies _from_ a value into owned
storage. `copy of` is the **call-site** counterpart to `ref to`, distinct
from the `copy` parameter annotation (§3.1.1, LDP-0012): a caller can
materialise an owned copy **without touching the callee's definition** ---
the spelling a reference argument needs when the parameter is an owning
`array of T`, because reference-to-owning conversion is otherwise a
compile error (§3.2.2, §4.2.12). `copy of T` is **not** a type and is not
introduced as a type constructor; `copy` is the parameter annotation and
`copy of` the expression operator. Because a reference is always
whole-range, `copy of` is a copy, not a shape change; materialising a
ranged _view_ (a shape change) stays deferred (§3.5.4).

**Read-only references.** `readonly` is a **capability modifier** on a
reference (or a view): it says the holder may not _write_ through it ---
no element/field writes, no `value at r = v`, no `grow`, no `shrink`, and
no lexicon content mutation. It replaces the earlier FFI-only `const ref`,
and it introduces no `const` keyword anywhere.

```lale
var ro as readonly ref of array of i32 = ref to xs   // ro is read-only; xs may still change
var ron as readonly ref of i32 = ref to n            // read-only storage reference
```

`readonly` names a **permission the holder is denied**, not a property
of the data: `xs` may still be changed through `xs` itself, through
another (writable) reference, or --- at the FFI boundary --- by the
foreign side (§3.3.3). It is therefore more honest than `const`, which
would suggest the data cannot change. Accepting a _declared_ capability
re-opens `ARCHITECTURE.md §5.2`'s "infer, don't declare" principle; the
justification is recorded in §3.6 and the decision in §8.1.2.

**Descriptor properties are read-only.** The address and shape properties
exposed to Lale code --- `text.ptr`, `text.bytes`, `text.chars`,
`binary.ptr`, `binary.bytes`, and an array's `ptr`, `rank`, `.elements`,
`.dimensions`, and (rank 1) `.capacity` --- may be read but not assigned:
`s.ptr = p` and `xs.elements = n` are compile errors. The ABI fields
`count` and `count_i` are not separate source properties; the compiler
owns the descriptor. This is a
targeted rule for the compiler-managed descriptors, not a general
`readonly` field modifier; enforcement is a work item (§4.1).

**Variance.** A writable reference may be passed or assigned where a
`readonly ref` is expected (the restriction is added); a `readonly ref`
may not be passed where a writable reference is expected or assigned to a
writable reference. The same rule applies to views. A view taken through a
`readonly ref` is itself `readonly`; a writable view cannot be obtained
from a read-only reference.

**Why a reference and not a raw `pointer`?** A raw pointer carries no
length or type safety; a count-carrying reference carries its source
type's descriptor --- `rank` and `count` / `capacity` for a rank-1 array,
`rank` and per-dimension counts for a rectangular array, `bytes` / `chars`
for `text`, `bytes` for `binary` --- so the length field, indexing, and
bounds checking work through it. A storage reference is typed and
lifetime-checked, so no `unsafe` keyword is needed; it is not a general
raw pointer (the raw-pointer model of `ARCHITECTURE.md §5.14` is intact).
A count-carrying reference is the **direct** non-owning form; a ranged
**view** (§3.5.3) is the **descriptor-following** form, holding a pointer
to the origin's descriptor (a pointer to a pointer), so it survives growth
at the cost of one extra indirection. The two are deliberately different
concepts.

**Escape.** A reference **escapes** when it is allowed to outlive the
storage it points at --- a dangling hazard. In 1.0.0 a reference **never
escapes the function that creates or receives it**. The compiler rejects
the following, extending the raw-pointer escape rule
(`ARCHITECTURE.md §5.14`). The escape checks themselves are **per-function
and syntactic**; the global-origin eligibility rule (second bullet) is
the one exception --- for count-carrying targets it rests on a
**whole-module** mutation analysis, because a function-local check cannot
see a resize or reassignment performed in another function or module:

- **Returning or globally storing a reference to a local.** A reference
  to a local of any value type --- directly, or through a field of a
  local struct --- must not be **returned** or **stored in a global**,
  because the local's storage is reclaimed when the function returns.
- **Returning or globally storing a reference to a global.** The
  reference itself may not be returned or stored in a global, because a
  stored reference would outlive the function that proved its origin
  valid. Taking a local reference to a global follows the target's rule:
  for a **storage reference** (scalar, `pointer`, struct, enum, optional,
  lexicon), the global/suite variable's storage address is stable for the
  whole run and reassignment updates the same slot, so a reference may be
  taken to any global or imported variable of those types; for a **count-carrying
  reference** (array, `text`, `binary`), a later `grow` / `shrink` /
  reassignment of that global, in some _other_ function or module, would
  invalidate the escaped reference, so only a module-private global whose
  referenced storage (including nested sub-objects) is provably never
  resized or replaced and whose binding is not shared across modules may
  be referenced (§8.1.2).
- **Returning a reference received as a parameter.** A `ref of T`
  parameter points at the caller's storage, which the callee cannot
  see, so its origin may or may not outlive the callee. Returning it
  is rejected (§8.1.2).
- **Returning or globally storing an FFI-origin reference.** A
  reference produced by an FFI `ref` / `readonly ref` return (§3.3.2) has
  an origin --- a foreign buffer --- whose lifetime and reallocation are
  outside the compiler's control, so it is treated like the other
  origins: returning or globally storing it is a compile error, even
  though the foreign buffer might still be alive. This is the same
  "not locally proven" rule as §8.1.2.

The check is **transitive through `type` values**: a struct that
contains such a reference is itself marked, so returning that struct or
storing it in a global is a compile error. §3.5.5 applies the same
boundary to ranged views.

**Suite storage.** A test suite reuses Lale's two-scope model: inside a
suite, the suite scope plays the role of the global scope, and each test
case is a function (`lale.md` § Testing, `ARCHITECTURE.md §4.5.7c`).
“Stored in a global” therefore covers a **suite-level variable**: returning
or storing a reference-carrying value there is rejected by the same rule,
for the same reason — the value would outlive the case that produced its
origin. Suite storage is also isolated: a suite cannot see another suite's
variables or functions, so no other suite can reach such a value either.

These four prohibitions are deliberate restrictions, not the final
word. A later version may relax them with **provenance / lifetime
analysis** --- tracking a global's outstanding references across
functions, or proving that a parameter's origin outlives the callee.
Relaxations of this kind are **additive**: every program valid under the
1.0.0 rules stays valid, because relaxing only admits programs that were
previously rejected. So 1.0.0 errs on the side of safety (§8.1.2).

**Freeze --- count-carrying references.** A count-carrying reference holds
a **copy** of the origin's descriptor --- `ptr`, `rank`, `count`,
`capacity` for a rank-1 array (`ptr`, `rank`, and per-dimension counts
for a rectangular array); `ptr`, `bytes`, `chars` for `text`; `ptr`,
`bytes` for `binary` --- not a pointer to the descriptor. So once such a
reference to an array is **taken**, that array must not be `grow`n,
`shrink`n, or reassigned for the rest of the function --- the freeze is
conservative and keyed on the `taken` mark (§3.5.5), not on whether the
reference is still used: any of the three would leave the reference with a
stale count or a released buffer. If the reference refers to an **element
or field** that owns its own buffer (a `text`, a `binary`, or a nested
array), that element or field must not be reassigned either --- the
element-level freeze of §8.1.2. For `text` and `binary`, reassignment is
the invalidating event. All of these are **compile errors** (the `taken`
mark of §3.5.5), and the text/binary rule is part of **Lale 1.0.0**.
Because a reference never escapes (§above) and no reference may be taken to
a global whose storage may be resized or replaced, or whose binding is
shared (§8.1.2), the freeze only has to hold for the rest of the function that
took the reference; there is no cross-function invalidation to track in
1.0.0 from Lale-controlled resizing or reassignment of Lale-managed
storage. This guarantee does not cover an FFI-origin reference (§3.3.2):
a foreign deallocator can still invalidate it, and use-after-release
follows the separate, warning-based foreign-lifetime contract of §3.3.2.

**Freeze --- storage references.** A storage reference holds the address
of the origin's storage slot, not a copy of a moving descriptor, so the
origin is **not frozen**. Reassigning the origin variable, field, or
optional updates the same slot and is visible through the reference; writing
`value at r = v` or through a projection updates the same slot and is
visible to the owner. No `taken` mark is set for a storage reference. A
count-carrying reference embedded in a struct still has its own freeze on
its own target: taking `ref to s.items` freezes `s.items` under the
count-carrying rule above, while a storage reference to `s` itself does
not freeze `s.items` because the struct's storage does not move.

**`taken` mark.** The `taken` mark is set only when a count-carrying
reference or view is **bound** --- stored in a variable, a parameter, or
a field --- so it can be used after the expression that created it. A
**transient** reference created and consumed within one expression
(`sum(copy of s.values)`, `g(ref to x)`) does **not** set the mark: it
cannot outlive that expression, and the origin cannot be resized or
reassigned inside an expression (those are statements, not expressions),
so there is nothing to freeze. Storage references do not use the `taken`
mark at all.

**Freeze scope.** The count-carrying freeze is **structural**: writing an
element --- `xs[i] = v`, or `r[i] = v` through the reference --- stays
allowed, because it neither moves the buffer nor changes the count. The
exception is a reference to an element that itself owns a buffer (`xs[i]`
a `text` / `binary` / nested array): reassigning that element is a
**compile error** under the element-level freeze (§8.1.2). A ranged view
is less restrictive, because it follows the descriptor and therefore
**survives growth**; it freezes only `shrink` and reassignment (§3.5.5).

**Scope.** `ref of T` covers every value type (numeric, `bool`, `byte`,
`char`, `pointer`, `text`, `binary`, arrays, structs, enums, optionals,
lexicons). `ref of ref of T` and `ref of view of T` remain rejected.
Collections of references (array elements and lexicon value types) remain
restricted transitively (§2.1.12; LDP-0005); a single struct field may
hold a reference. The former "only count-carrying types" scope and the
deferred general-reference open point (§8.1.1) are superseded by this
section.

#### 3.1.5 The operation matrix

The table below is the single reference for what each kind of value may
do. Its three columns are: an **owning array** (`array of T`, which owns
and frees its buffer), a **writable reference** (`ref of T`), and a
**read-only reference** (`readonly ref of T`). "Rebinding the variable"
means pointing the reference somewhere else; "reassigning the origin" means
changing the array the reference refers to. Those two are different, and
the difference is the place most likely to confuse a reader.

| Operation                                                                 | Owning array (`array of T`)                                           | Writable reference (`ref of T`)                                                                                      | Read-only reference (`readonly ref of T`)                    |
| ------------------------------------------------------------------------- | --------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| Read elements (`x[i]`)                                                    | yes                                                                   | yes (through the copied pointer)                                                                                     | yes                                                          |
| Write elements (`x[i] = v`)                                               | yes                                                                   | yes (writes through the pointer)                                                                                     | **forbidden** through the holder                             |
| `grow` / `shrink`                                                         | yes, subject to §2.1.8 / Annex B                                      | **forbidden** --- needs an owning binding                                                                            | **forbidden**                                                |
| Reassign the whole binding                                                | yes --- deep copy (`a = a` is safe)                                   | rebind the _variable_: yes (local); reassign the _origin_: **forbidden** while it lives (freeze, §3.1.4)             | same distinction                                             |
| Replace an owned-buffer element / field (`xs[i] = row`, `s.name = "new"`) | yes (mutation target)                                                 | **forbidden** (element-level freeze, §8.1.2; a reference to an array never replaces an owned-buffer element, §3.1.1) | **forbidden** through the holder                             |
| Whole-origin access (`value at r`)                                        | n/a                                                                   | read returns a copy (`O(n)`); write is **forbidden** (whole-origin replacement)                                      | read returns a copy; write **forbidden**                     |
| Pass as a by-value parameter (no pass mode; LDP-0012)                     | deep copy, `O(n)`                                                     | descriptor copy, `O(1)`; writes visible to the caller                                                                | descriptor copy, `O(1)`; writes forbidden through the holder |
| Return, or store in a global                                              | yes (heap value moves / copies; stack or static value copies to heap) | **forbidden** --- a reference never escapes (§3.1.4)                                                                 | **forbidden** --- same                                       |
| Destroy at scope exit                                                     | frees its buffer (skipping non-heap payloads, §3.1.2)                 | frees nothing (the origin still owns it)                                                                             | frees nothing                                                |

The **owning-array column assumes no live reference or view**: taking
`ref to` an array, or a ranged view of it, freezes `grow`, `shrink`, and
reassignment of that array for the rest of the function (§3.1.4, §3.5.5),
even after the reference or view is no longer used. The cells marked
"yes" above are the un-frozen baseline.

Passing a `ref of T` value to an owning `array of T` parameter is a
**compile error** --- neither direction converts implicitly (§3.1.4). The
explicit spellings are `copy of r` at the call site (an owned copy,
`O(n)`) or declaring the parameter as `xs as ref of array of i32` and
passing `ref to x` (no copy); §3.2.2 shows both. There is no `ref`
parameter pass mode: every parameter is by value (LDP-0012).

A reference may be **assigned between reference variables** (`r2 = r1`):
that rebinds `r2`'s reference value to `r1`'s origin and is the "rebind the
variable" cell above. For a count-carrying reference the freeze stays
conservative: the origin `r2` used to point at remains `taken` until the
end of the function, even if no reference to it is used again (§3.5.5).
A storage reference has no `taken` mark and simply points at the new
origin's storage slot.

### 3.2 Struct arrays: the `inline` field

C stores an array inside a struct as **inline bytes**
(`struct { int coords[3]; }` is 12 bytes, not a pointer). A dynamic
array is a 32-byte descriptor (at rank 1), so a naive `char[14]` field
would put a descriptor where C expects 14 inline bytes --- and there would be no pointer
to hand across the C boundary. The `inline` modifier reconciles the two.

#### 3.2.1 `inline array of T of n elements` --- a fixed inline field

`inline` is a **field-only** type modifier, allowed **only inside a
`type` definition** (never in a `var`, a parameter, or a return type ---
a hard grammar rule, not a convention):

```lale
type Sample
    t as f64
    values as inline array of i32 of 3 elements
end type
```

`inline array of i32 of 3 elements` lays out three **contiguous** inline
`i32`s (12 bytes) with the alignment of `i32` --- byte-for-byte
identical to the C array **member** `int values[3]`. The extent must be
a **positive compile-time constant**; a runtime count is the deferred flexible
form below. The **enclosing** struct is C-compatible only when its
**complete** layout --- field offsets, padding, alignment, and every
field's type --- is verified against the target ABI (§4.2.3, §4.2.5), not
merely because one field is an inline array.

`inline` is the **enforced** form of the layout optimisation of §6.1.3:
the count is fixed, and the buffer is the field's own bytes rather than
a heap allocation. It exists only for the C FFI context --- it is
field-only, and its purpose is to reproduce a C array member --- so a
Lale programmer cannot use it to force stack allocation of an ordinary
variable. The field may also carry a **rank**, and then it is the one
rectangular array form in Lale:
`inline 2D array of i32 of 5 by 3 elements` is a fixed C `int[5][3]`
member. Its rectangle is part of the ABI, so there is nothing to grow
(§2.1.7).

The element type must have a defined C layout: `i8` / `i16` / `i32` /
`i64`, `u8` / `u16` / `u32` / `u64`, `f32` / `f64`, `byte`, `bool`,
`pointer`, or a `type` whose own layout is verified C-compatible. `char`
(4 bytes --- a Unicode code point, not C's 1-byte `char`), `f16`, `text`
/ `binary`, `T?`, and dynamic arrays are excluded (§8.1.2).

The **flexible** form, `inline array of T of len elements`, is a C99
flexible array member: a trailing field whose element count is read from
another (named) field `len` at construction. It is **deferred** (§6.2) --- it needs variable-sized-struct semantics.

#### 3.2.2 Reading an `inline` field yields a reference

Reading an `inline` field produces a **reference** --- a value of type
`ref of array of T` (§3.1.4) --- a non-owning, whole-range view of the
inline bytes. A reference is part of **Lale 1.0.0** (it is what `inline`
fields and FFI `ref` returns produce); only the _ranged_ view (§3.5)
is deferred. The same type is what `ref to x` yields for an owning array
(§3.1.4). Its `.elements` is `n` (the rank-1 descriptor's internal `count` is `n`)
and its `ptr` addresses the inline bytes. No copy occurs, and the ordinary
array operations --- `.elements`, indexing,
iteration --- apply unchanged:

```lale
fn sum(xs as array of i32) returns i32
    var total as i32 = 0
    loop var i as u64 from 1 to xs.elements
        total = total + xs[i]
    end loop
    return total
end fn

// s is built elsewhere; s.values holds three inline i32s (a ref of array of i32)
write sum(s.values)            // ❌ compile error: ref of array of i32 → array of i32 is not implicit
write sum(copy of s.values)    // ✅ owned copy of the three inline elements (O(n))
```

The same `sum` works on any origin, but the conversion must be explicit
--- `s.values` is a `ref of array of i32`, and there is no implicit
conversion to the owning `array of i32` parameter (§3.1.4) --- so
`copy of s.values` materialises an owned copy, while a parameter declared
`xs as ref of array of i32` (§3.2.3) accepts `s.values` with **no copy**.

#### 3.2.3 `ref of array` over an `inline` field

Because the field is inline bytes rather than a descriptor, a parameter of
type `ref of array of i32` receives a materialised reference descriptor:

```lale
fn sum(xs as ref of array of i32) returns i32
    // no copy: xs refers to s's inline bytes
    ...
end fn

write sum(s.values)   // s.values is already a ref of array of i32
```

The compiler (1) takes the field's address, (2) materialises a reference
descriptor `{ ptr = address of s.values, count = 3, capacity = 3 }` on the
stack, and (3) binds `xs` to it. The result is **mutable elements, not a
reassignable variable**: `xs[i] = v` writes through the reference descriptor
into the inline bytes, but whole-origin replacement (`value at xs = other`)
would replace the inline field and is rejected. Resizing is likewise
unavailable for a reference: `grow` and `shrink` require an **owning**
binding (§3.1.1), and a reference is never one, so any attempt to resize
through a reference is a **compile error**, regardless of where the
reference came from.

**Freeze.** A reference into an `inline` field points at the struct's
own bytes, so reassigning the containing struct while the reference is
live is a **compile error**, and so is reassigning the field itself
(`s.values = other`) --- either would overwrite the bytes. If the struct
is an element of an array, taking the reference also marks the root
array as `taken` (§3.5.5). Element writes through the reference remain
allowed.

#### 3.2.4 Bounds checking, without `unsafe`

Both `inline` forms get the ordinary runtime bounds check
(`ARCHITECTURE.md §5.12`): the fixed form checks against the extent `n`;
the flexible form (deferred, §6.2) checks against a runtime field.
The only thing the check cannot catch is a count field that overstates
the real buffer --- the same "corrupted count" hazard a `text.bytes`
field can present. The descriptor fields are **read-only** (§3.1.4), so safe
Lale code cannot change the count; an `unsafe` write or a foreign buffer
that lies about its extent remains the programmer's responsibility, not
a reason to mark the field `unsafe`.

### 3.3 The C FFI boundary

An **FFI** (Foreign Function Interface) is the point where Lale code
calls, or is called by, code written in another language --- here, C. At
this boundary Lale's automatic rules (ownership, bounds checking, the
descriptor) no longer apply, and the programmer must state how a
foreign pointer is owned and freed.

#### 3.3.1 Ownership and the `C` boundary

A C function can hand Lale a pointer that Lale must **not** free, or one
that Lale **must** free --- and there is no way to tell from the pointer
alone. Since a Lale dynamic array is **owning and auto-freed**,
installing a foreign pointer in the descriptor without taking ownership
would make Lale free a buffer it does not own (and the descriptor fields are
read-only, §3.1.4). Ownership at the boundary is therefore **explicit,
with no default**, using the existing `ref` / `copy` keywords and the
`readonly` capability:

| Modifier       | Meaning at the FFI boundary                                                |
| -------------- | -------------------------------------------------------------------------- |
| `ref`          | **reference** --- non-owning; Lale never frees the buffer                  |
| `copy`         | **own a copy** --- deep-copy into a Lale-owned buffer that Lale auto-frees |
| `readonly ref` | **reference, read-only** --- like `ref`, plus "may not write through it"   |

`readonly` is the general **capability modifier** of §3.1.4 (it forbids
writes through the holder); at the FFI boundary it carries the same
meaning, mirroring C's `const`.

An array **return** must carry one of the three --- omitting the
modifier is a compile error, because the compiler cannot infer who owns
the buffer:

```lale
// Non-owning: Lale never frees the buffer.
import fn signature ints_view(n as u64) returns ref of array of i32 of n elements

// Owning: Lale deep-copies, and frees the copy at scope exit.
import fn signature ints_copy(n as u64) returns copy array of i32 of n elements

// Non-owning and read-only.
import fn signature ints_ro(n as u64) returns readonly ref of array of i32 of n elements
```

The declaration is a **claim about the foreign code**, not something the
compiler can verify: the programmer must read the C documentation and
state who frees the buffer. Every language with an FFI puts that burden
on the binding author --- C, Rust, Go, and Swift all require the binding
to encode the foreign ownership contract.

Beyond **who frees**, a foreign declaration also states **how long the
buffer stays usable**. A `ref` or `readonly ref` to a foreign buffer is
valid only while the foreign allocation remains **alive, at the same
address, and with the declared extent**. `readonly` does not change this
--- it forbids writes through the Lale reference, not foreign reallocation
or release --- so the library must keep the buffer stable for as long as
Lale uses the reference, and the binding author is responsible for that
guarantee (§3.3.2).

The FFI boundary is spelled with the **`C` modifier**. Lale has **two
export forms**, because the two audiences have different ABIs (the
byte-level layouts and calling rules each audience expects):

| Form          | Audience  | ABI                         | `array of T` parameter? | Symbol name  |
| ------------- | --------- | --------------------------- | ----------------------- | ------------ |
| `export fn`   | Lale code | Lale ABI (array descriptor) | yes                     | mangled      |
| `export C fn` | C code    | C ABI (pointer + count)     | no                      | plain C name |

`C` is a **contextual modifier**, meaningful only immediately after
`export` --- consistent with Lale's "no reserved words" rule. It marks
the **C ABI** and ties the symbol name to it: Lale-internal names are
**mangled** (the compiler rewrites them into a unique encoded form),
while C names are left plain (`ARCHITECTURE.md §4.6`). The import side
carries no marker, because `import fn signature` is already
unambiguously the C → Lale form (`lale.md` § _Importing C Function
Signatures_): there is no second thing an `import fn signature` could
mean. The asymmetry is deliberate --- `C` disambiguates an **export**,
which would otherwise read as Lale-to-Lale.

```lale
// Lale-to-Lale export — the Lale ABI; a dynamic array parameter is fine
export fn total(xs as array of i32) returns i32
    var sum as i32 = 0
    loop var i as u64 from 1 to xs.elements
        sum = sum + xs[i]
    end loop
    return sum
end fn

// C export — the C ABI; only C-compatible types are allowed
export C fn total_c(data as pointer, count as u64) returns i32
    // `data` points at `count` i32s; index them with `unsafe value at`
    ...
end fn
```

```lale
// ❌ compile error: an `array of T` has no C layout
export C fn bad(xs as array of i32) returns i32
    ...
end fn
```

**Which types may cross a C-ABI export.** The declaration _is_ the C
signature, so every parameter and the return must have a C layout of its own.
The permitted set is:

- `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32`, `u64`, `f32`, `f64` --- the
  fixed-width integers and floats, whose C equivalents are the `stdint.h`
  types and `float` / `double`;
- `byte` --- an octet (`uint8_t`);
- `bool` --- a one-byte `_Bool`-compatible value;
- `pointer` --- a C `void *` (Lale has only raw pointers);
- a user-defined `type` whose every field is permitted and which is not
  recursive. An `inline array of T of n elements` field is permitted when `T`
  is: its elements are contiguous, so it is a C array member. The field
  types, layout, and calling convention must match the foreign declaration;
  the compiler checks the Lale side only.

A declared physical unit on a permitted scalar does not change its C type; the
unit remains a Lale-side check. Everything else is rejected: `array of T` (a
descriptor), `text` / `binary` (fat pointers; the import direction has its own
`ref` / `copy` rules, §3.3.2), `T?` (a packed `{ is_present, value }` struct),
enums (a tag plus a variant payload), references (`ref of T`, a non-owning Lale value),
`f16` (no portable C type), `char` (a 4-byte Unicode scalar value, not C
`char`), and a `type` with an owning field (its buffer may be freed only by
Lale's allocator). Passing an array to C takes two explicit parameters, a
`pointer` and an element count.

The **byte-level layout** of these types --- sizes, alignments, padding, and
the parameter/return registers --- is fixed by `ABI_SPECIFICATION.md §4`; this
section fixes which types may cross, not their representation.

```lale
// ✅ Lale → C: the caller passes the data pointer and the count explicitly (§4.2.5).
import fn signature c_sum(data as pointer, count as u64) returns i32

var xs as array of i32 = [10, 20, 30]
write c_sum(xs.ptr, xs.elements)
```

The call has the same arity as the declaration --- one argument per
declared parameter --- so the ordinary argument-count rule applies;
nothing is silently expanded. `xs.ptr` is the address of the element
buffer and `xs.elements` is its element count.

**A unit note.** `xs.elements` carries the unit `<elements>`, while the
imported parameter `count as u64` declares no unit. Unit checking
follows `lale.md`: a mismatch against a **declared** unit is an
**error**, in a Lale-defined function and in an import alike. A
parameter that declares no unit has no declared unit to mismatch; for an
**imported** parameter the compiler emits a **warning** instead, because
a foreign declaration carries no unit information and the binding author
is responsible for the match. To make the contract checked, declare the
unit in the import (`count as u64 in <elements>`) and a mismatch becomes
an error. The same warning applies to `text.bytes` (`<bytes>`) and
`binary.bytes` passed to unitless C parameters.

**Multidimensional FFI.** For a rank-prefixed rectangular array, `m.ptr`
addresses one contiguous row-major `T` buffer. A C function expecting
`T *` may receive it only when the declared C signature and explicitly
supplied extents agree. The array descriptor is not automatically
expanded into pointer and dimensions. A jagged `array of array of T` is
not a flat `T` buffer and must not be passed as one --- a binding passes
each row's `ptr` and count separately, for example a loop that fills a C
`const T**` and a parallel `size_t` length array.

The ownership marking (`ref` / `copy` / `readonly ref`, above) applies
to a value that **crosses from C into Lale**: an `import fn signature`
**return value**. An `export C fn` parameter is also C → Lale data, but
it is a bare `pointer` + `count` --- an array cannot cross the C ABI ---
so it has no spelling for these modifiers: the C caller owns the buffer,
and Lale must not free it.

Ownership stays with the allocating side in the other direction too.
Lale owns `xs` and only lends its data pointer for the duration of a
call, so C must not retain it; the C caller owns `data`, and Lale must
not free it.

**Ownership is visible in the value.** A reference result (`ref`) stays
**non-owning**: it cannot be bound to an owning `array of i32`, because
the compiler would then free a buffer it does not own. Taking ownership
requires the explicit `copy`.

#### 3.3.2 Return values

**Case A --- the import is a bare pointer (no array-ness, no count):**

```lale
// C: int* make_ints(size_t n);   // malloc'd; the caller owns and frees it
import fn signature make_ints(n as u64) returns pointer

var p as pointer = make_ints(5 as u64)
free(p)   // you own it, free it
```

Here `free` is correct only because this buffer came from the **platform
allocator** --- the system's memory manager, the one `malloc` and `free`
talk to --- as the `malloc'd` comment states. For a buffer from a
library with its **own allocator** (its own matching pair of
allocate/release functions), `free` is wrong --- the library's release
function is the only valid one (see the prominent example below).

**Case B --- the import returns an array.** Two ownership modes. Unlike
Case A, the two array declarations use **different foreign contracts**,
because `copy` is only valid when the foreign side retains the original
(§8.1.2).

_Own a copy (`copy`) --- the 1.0.0 path:_ the foreign side is a **getter
that retains ownership** of the buffer it hands back.

```lale
// C: const int* lib_ints(size_t n);   // pointer into library-owned storage; the library retains it (caller must not free)
import fn signature lib_ints(n as u64) returns copy array of i32 of n elements

var xs as array of i32 = lib_ints(5 as u64)   // a Lale-owned deep copy; the library still owns the original
write xs[1]
```

`copy` deep-copies the foreign buffer into Lale-owned memory; `xs` is an
ordinary owning array. Because the library retains the original, Lale
**must not** free it, and neither must the program --- the library's own
release, if any, is the only valid one. A **transferred** allocation
cannot be handled by `copy`: the program would hold only the copy and no
pointer with which to release the original. `copy` is therefore
restricted to the case where the foreign side **retains** the original
(§8.1.2).

**Not to be confused with `copy of` at a call site.** The `copy` here is
a **return-mode modifier** on an `import fn signature` --- it declares,
once, that the foreign function returns a buffer whose original the
library retains, so Lale makes and owns a copy. `copy of x` (§3.1.4) is a
**call-site expression** that materialises an owned copy of a reference
(or of an owning value) at a particular call. The two are distinct: the
first is a property of a foreign declaration, the second an operator on
a value.

_Reference (`ref`) --- non-owning:_

```lale
// C: int* lib_alloc_ints(size_t n);   // library-allocated; release with lib_free, not free()
import fn signature lib_alloc_ints(n as u64) returns ref of array of i32 of n elements

var xs as ref of array of i32 = lib_alloc_ints(5 as u64)   // non-owning reference; count = 5
write xs[1]
lib_free(xs.ptr)   // the program frees the ORIGINAL with the library's own deallocator
```

`ref` is non-owning: Lale never frees the buffer. The non-owning binding
type is `ref of array of T` (§3.1.4). `lib_free` here stands for the
library's **own** release function --- never `free` (see the prominent
example below).

Here the extent clause `of n elements` is not a type-level count --- the
array type carries no count --- it is an FFI-import **count binding**:
the returned array's `count` is the runtime value of the `n` parameter.

A foreign declaration is a claim about the C code, which the compiler
cannot verify. One claim it _can_ check cheaply: for a non-empty buffer
(`n > 0`), a **null** pointer handed back by `ref` / `copy` /
`readonly ref` is a contract violation, not a valid array. The runtime
rejects it with a clear error instead of reading through null. The same
check applies to `text` and `binary` returns.

**Prominent example --- a library with its own allocator.** Many C
libraries do not use the platform allocator, so `free` is simply
**wrong** for their buffers: the library provides the only function that
may release them. Lale therefore never releases a foreign buffer --- the
program must, with the library's own function:

```lale
// FFTW allocates with fftw_malloc and releases with fftw_free — NOT free():
//   double *fftw_alloc_real(size_t n);
//   void    fftw_free(void *p);
import fn signature fftw_alloc_real(n as u64) returns ref of array of f64 of n elements
import fn signature fftw_free(p as pointer) returns nothing

var x as ref of array of f64 = fftw_alloc_real(1024 as u64)   // x refers to the library's buffer
// ... use x ...
fftw_free(x.ptr)   // ✅ the library's own deallocator — never free(x.ptr)
```

This is why foreign-buffer deallocation is a **requirement**, not an
open point: a language that insisted on freeing the original itself
could not use any library with a custom allocator.

**Lifetime after release.** A foreign deallocator call (`fftw_free`,
`lib_free`) invalidates **every** reference and alias to that buffer.
After it, the reference value still exists syntactically --- and copies
of it may exist --- but using any of them is **undefined behaviour**:
Lale does not auto-invalidate references to foreign storage, and the
binding author must ensure no alias is used after release. Lale follows
its existing raw `allocate` / `release` rule here (`lale.md` § _Memory
Safety_): obvious double-release and use-after-release of a foreign
buffer are a **flow-insensitive warning**, not a guarantee --- it does
not catch aliased or inter-procedural misuse. A future **consuming
release** that consumes the reference so the compiler can reject
use-after-release by definite assignment is deferred (§8.1.3), not an
`unsafe`-keyword change.

**Text and binary returns.** The extent clause uses the type's element
unit: bytes for `binary`, code points for `text`. Both ownership modes
are available, exactly as for an array: `ref` is non-owning, `copy`
deep-copies into Lale-owned storage.

```lale
import fn signature read_buf(n as u64) returns ref of binary of n bytes
import fn signature read_buf_copy(n as u64) returns copy binary of n bytes

import fn signature read_text(n as u64) returns ref of text of n chars
import fn signature read_text_copy(n as u64) returns copy text of n chars
```

`ref of binary of n bytes` is a non-owning reference whose `ptr` is the
foreign buffer and whose `bytes` is the runtime value of `n`; Lale never
frees it. `copy binary of n bytes` copies exactly `n` bytes into a
Lale-owned buffer that is auto-freed at scope exit. The same restriction
as for an array applies: `copy` is for a getter that keeps the original,
because a transferred allocation would leave the program without a
pointer with which to release it (§8.1.2).

`text` counts code points, so its **descriptor** --- the small structure
that describes a buffer, its pointer plus its lengths --- is spelled in
chars. The runtime scans from `ptr` until it has counted `n` code
points, sets `bytes` to the number of bytes consumed, and checks the
`text` invariant --- a **null terminator** (a zero byte that marks the
end of a C-style string) at `ptr[bytes]`. The existing
`__lale_construct_text_in_place` helper performs this scan and returns
an owning `text`, so it is the natural implementation of
`copy text of n chars`; the reference path needs the same scan to fill a
reference descriptor (or a sibling helper returning `ref of text`). The scan
is `O(bytes)`; it counts code points but performs **no implicit UTF-8
validation** --- the binding author must ensure the bytes are valid. A
missing terminator or fewer than `n` code points is a runtime failure.
Because the scan reads until it has counted `n` code points **before**
checking the terminator, a buffer that is too short --- a missing
terminator, or a hostile or buggy source that understates its length ---
is read **out of bounds during the scan**, before the failure fires. The
`text` scan is therefore only for **trusted** sources whose terminator
the binding author has verified. For **untrusted or unverified** sources,
bind as `binary of n bytes` instead: `binary` copies exactly `n` bytes
with no terminator scan, so it is safe by construction.
For `ref`, the buffer remains foreign and is never freed by Lale; for
`copy`, the copy is Lale-owned and the original is never freed by Lale.

**`n == 0` is a special case.** For an empty result the returned pointer
may be **null** (a C function commonly returns `(NULL, 0)` for "no
data"), and no terminator is read: the runtime constructs an empty
`text` (`chars == 0`, `bytes == 0`) without dereferencing `ptr`. This
applies to both `ref text` and `copy text` returns. `binary` needs no
such rule --- it has no terminator invariant.

#### 3.3.3 `readonly ref` --- what it does and does not promise

`readonly ref` is a **Lale-side "will not write through it" marker** ---
the §3.1.4 capability modifier applied at the boundary. It does not stop
the foreign side from mutating the buffer --- C can still write through
its own pointer, another alias, or another thread. This is the same
weakness as C's own `const` (and Rust's `*const T`), and it is inherent
to FFI: no language can prevent foreign code from mutating data it still
holds. Therefore:

- `readonly ref` is **a declaration of the interface contract**, not
  an immutability guarantee. The compiler must **not** use it to
  licence optimisations that assume the buffer is stable across reads
  (for example, caching a value it read once).
- The only mode that gives a real "it will not change under me"
  guarantee is `copy` --- after the deep copy Lale owns a private
  buffer that C cannot reach.
- Concurrent mutation is a separate data-race and memory-model
  concern, outside this design.
- `readonly` governs **safe code**. Reading the raw address field
  (`s.ptr`, `xs.ptr`) and writing through it with `unsafe value at` is
  outside the guarantee --- the same way C's `const` can be cast away.
  `unsafe` is the explicit escape hatch, not a hole in `readonly`.

`readonly` is **not FFI-scoped**: it is a general capability modifier on
a reference or a view (§3.1.4), and it is not a `const` keyword --- the
same word forbids writes through a Lale reference. What is specific to
the FFI boundary is only the _caveat_ above: there, `readonly` cannot
promise that the data is stable, because the foreign side is outside the
compiler's control (`ARCHITECTURE.md §5.2`).

#### 3.3.4 Deferred: zero-copy + own

A third mode --- wrap a `malloc`-compatible foreign buffer and **take
ownership without copying** (Rust's `Vec::from_raw_parts`) --- is
deferred to **2.0.0** as an `unsafe`, purely additive operation (no ABI
change, no breakage). It must be explicit, because the compiler cannot
verify that a foreign pointer really came from a compatible allocator.

Many real libraries need exactly this: FFTW (`fftw_free`), GSL
(`gsl_vector_free`), libcurl (`curl_free`), GLib/GTK (`g_free`), SDL
(`SDL_FreeSurface`), and OpenCV (`cvReleaseMat`) all hand back owned
buffers paired with **their own** free function.

### 3.4 Rendering arrays and views

- **`write` and embedded values** use plain array formatting, with no
  type or unit annotations. An empty rank-1 array is displayed as `[]`,
  and a one-element array containing zero as `[0]`, matching the source
  literals, so output can be copied back as source unambiguously. An
  array and a view of it render identically.

- **`debug` and structured diagnostics** use JSON that states the
  element **type and unit once for the whole array**, not per element
  (`unit` is `""` when the array is unitless), and includes a
  `dimensions` list. Including dimensions is necessary to distinguish
  rectangular shapes with the same values, especially shapes with a zero
  extent. JSON also distinguishes an empty array (`"values": []`) from a
  one-element zero array (`"values": [0]`) without relying on the Lale
  literal spelling:

  ```text
  debug arr   // {"type": "i32", "unit": "", "dimensions": [3], "values": [1, 2, 3]}
  debug m     // {"type": "i32", "unit": "", "dimensions": [3, 0], "values": []}
  ```

The once-only rule follows from the shape of the data: an array is
**homogeneous**, so repeating `type` and `unit` on every element would
repeat one fact. A struct is **heterogeneous**, so its existing
per-field annotations (each field has its own type and unit) stay as
they are. This is the one intentional difference between the array and
struct debug formats.

A **ranged view** is a separate feature, recommended to follow 1.0.0
(§6.2). It is the deferred part of non-owning access --- the
**sub-range** window (`view of T`, `xs[a to b]`) with its own freeze and
invalidation rules. Whole-range references (`ref of array of T`) are
already part of 1.0.0 (§3.1.4).

### 3.5 Views

#### 3.5.1 What a view is

A **view** is a non-owning window onto a contiguous range of elements of
an array (or of `text` / `binary`). It is non-owning; it never copies
and never owns, so it is never freed and never triggers a deep copy.

The name **`view`** was chosen because it states the semantics directly;
`slice`, the term used by several other languages, means a _copy_ in
Python and Ruby --- the communities closest to Lale's audience --- so it
would mislead exactly the readers Lale targets.

#### 3.5.2 Creating a view

A view of a Lale array is created with a ranged subscript
`origin[first to last]`, with inclusive, 1-based bounds and **no**
`from`:

```lale
var temps as array of f64 = [273.15, 300.0, 310.5]
var mid as view of array of f64 = temps[2 to 3]   // elements 2..3, inclusive
write mid                                        // [300, 310.5]
mid[1] = 301.0                                   // writes through the view into temps[2]
```

- **Type:** written `view of T`, where `T` is the **source type** (for
  example `view of array of i32`, `view of text`) --- the same
  convention as `ref of T` (§3.1.4) --- mirroring the existing
  constructor-family form `array of T`. The source type is always
  explicit --- no inference --- consistent with Lale's
  no-implicit-conversion rule.
- **Unit:** a view inherits the type and unit of its origin.
- **Range validity:** the bounds must satisfy
  `1 ≤ first ≤ last ≤ the origin's count` --- `origin.elements` for a
  **rank-1** array, `origin.chars` for `text`, `origin.bytes` for
  `binary`. (For a rectangular array the meaning of `m[a to b]` is an
  open view-layer decision, §8.1.1; the `origin.elements` bound here is
  rank-1 semantics for now.) A
  **constant** violation --- an inverted range like `xs[3 to 2]`, or a
  bound out of range like `xs[0 to 3]` or `xs[2 to 99]` --- is a
  **compile-time error**; a **runtime** violation **aborts** with a
  clear message. (A tolerating variant that treats it as a no-op is a
  possible future extension.) An _array_ may be empty (§2.1.3), but a
  view cannot have an inverted range; a zero-count view, if wanted,
  needs a separate spelling.
- **`[a to b]` vs `[a]`:** `origin[a]` is the single element at index
  `a`; `origin[a to b]` is a view of the range `a…b`. Only the ranged
  form creates a view.
- **`text` / `binary`:** the same syntax applies. `myText[i]` returns
  a `char` --- the i-th **code point** (no unit) --- and `myBinary[i]`
  returns a `byte` --- the i-th **byte** (no unit). A ranged subscript
  gives a non-owning view: `myText[3 to 5]` is a view of code points
  3...5 and `myBinary[3 to 5]` a view of bytes 3...5 (a pointer to the
  origin plus `first` and `last`). Code points --- not grapheme
  clusters --- are Lale's unit, matching the `chars` field of `text`
  (`ARCHITECTURE.md §5.14a`, §5.14c); grapheme clustering is an
  explicit non-goal. (Code-point indexing scans the UTF-8 bytes from
  the start of the string, so `myText[i]` costs `O(i)`.) A `text` view
  stores **code-point indices** (`first`, `last`), not byte offsets:
  access scans UTF-8 from the origin's start, so `mid[i]` costs
  `O(first + i)`. This is the UTF-8-everywhere choice; a byte-offset
  text view is rejected. A `binary` view stores byte indices, but it
  is a view of a different type.

`view`, `of`, and `to` are **contextual**, not reserved words,
consistent with Lale's "no reserved words" rule.

#### 3.5.3 Representation, by form and origin

What a non-owning access stores depends on its **form** --- a ranged
`view` or a whole-range `ref` --- and, for a view, on whether the origin
has a **Lale descriptor** (a descriptor that can be followed after
reallocation):

| Form                               | Origin                                    | Lale descriptor? | Result                                                     |
| ---------------------------------- | ----------------------------------------- | ---------------- | ---------------------------------------------------------- |
| `xs[a to b]` (ranged view)         | a Lale dynamic array, `text`, or `binary` | yes              | a **ranged view** `{ descriptor: pointer, first, last }`   |
| `ref to x` (whole-range reference) | a Lale dynamic array, `text`, or `binary` | yes              | a **reference**: a copy of the source descriptor           |
| field read / `ref` FFI return      | inline bytes, or a foreign C buffer       | no               | a **reference**: a descriptor copy with `capacity = count` |

**Observable semantics are identical** in all cases --- the source-level
length property (`elements` for arrays, `chars` for `text`, and `bytes`
for `binary`), indexing, iteration, non-owning access, and the escape
rule. The underlying ABI fields can differ (`count` for a rank-1 array,
`count_i` for rectangular extents, and `chars` / `bytes` for `text` /
`binary`). Only the _representation_ differs, and it is dictated by the
form and the origin:

- **A ranged view of an origin with a descriptor** (a Lale array, `text`,
  or `binary`). The view stores a pointer to the origin's descriptor plus
  the range bounds. The extra hop is deliberate: the descriptor lives in
  the array variable's slot and does not move, so when the array grows
  and its buffer is reallocated, the view re-reads the descriptor and
  keeps seeing the correct buffer. This is what makes a view **survive
  growth**.
- **A reference** (`ref to x`, an `inline` field read, or an FFI `ref`
  result). There is no descriptor to follow in the inline / foreign case,
  and `ref to` deliberately chooses the direct form even when one
  exists, so the reference is a copy of the source type's descriptor ---
  `{ ptr, rank, count, capacity = count }` for a rank-1 array (a
  rectangular array's descriptor is copied directly, with no capacity),
  `{ ptr, bytes, chars }` for `text`, `{ ptr, bytes }` for `binary`
  --- whose `ptr` addresses the buffer directly (§4.2.4). A reference
  to an owning rank-1 array copies the origin's capacity (which may
  exceed `count`). A descriptorless inline/foreign rank-1 reference instead
  uses synthetic `capacity = count`; at count zero it preserves the
  origin pointer verbatim (the runtime does not null it). The owning-array
  invariant
  `capacity == 0 ⇒ ptr == null` does not apply to this non-owning
  reference, whose pointer cannot be dereferenced at zero count. A direct
  reference cannot survive reallocation, so its origin is frozen against
  growth, shrinkage, and reassignment (§3.1.4).

This distinction is also why reading an `inline` field yields a
**reference** (`ref of array of T`, §3.2.2) rather than a ranged view:
there is no Lale descriptor, so the natural form is "the whole buffer,
reference."

The descriptor's **address must be stable** for growth to be survivable. The
first bullet's guarantee holds only while the descriptor does not move: for
a **top-level array variable** the descriptor lives in that variable's slot
and never moves, so a view of it survives growth. For an **array-valued
element of another array** in a jagged `array of array of T`
(`rows[i]`, §2.1.7) the descriptor lives _inside the outer array's buffer_.
The **root-freeze rule** settles this: taking a
reference or view of `rows[i]` marks the root `rows` as `taken`, so `rows`
cannot grow, shrink, or be reassigned while the access lives (§3.5.5), and
(conservatively) no row of `rows` may be resized. The descriptor therefore
cannot move, and the view stays valid. The cost is that a view of
`rows[i]` freezes the whole outer array, not just row `i`.

The jagged discussion above does not apply to a **rectangular** array: a
rectangular payload has **no per-row descriptors**. `m[i]` on a
`2D array of T` selects a contiguous lower-rank region of the single
payload, not an independently stored array value. A reference to that
region --- `ref to m[i]` --- is therefore a **direct** reference into the
frozen payload, exactly like a descriptorless `inline` or foreign origin:
there is no origin descriptor to follow, and none is needed, because the
root-freeze rule prevents `m` from reallocating while the reference
lives. For a rank-2 `m`, `ref to m[i]` is a rank-1 reference whose
descriptor is `{ ptr = address of row i, rank = 1, count = the column
extent, capacity = count }` --- the synthetic `capacity == count` of the
descriptorless-origin row above, because the selected region has no
independent spare capacity. It therefore exposes `.capacity`, because the
result is rank 1, reporting that synthetic value. The same applies at
any rank: selecting one index of an `r`-dimensional rectangular array
yields a reference of rank `r - 1` whose counts are the remaining
extents, with no capacity field when `r - 1 > 1`.

**References and views are distinct.** A `ref of T` holds a **direct
pointer to the data** (a copy of the source descriptor): it is the cheapest
non-owning form, and it freezes the origin's growth, shrinkage, and
reassignment so the pointer cannot dangle. A `view of T` holds a
**pointer to the origin's descriptor** --- a pointer to a pointer, since the
descriptor's first field is `ptr` --- so it follows the buffer across
reallocation and **survives growth**; it freezes only `shrink` and
reassignment. The extra indirection is the price of growth-safety. They
are two types, not one type with two names.

#### 3.5.4 Passing a view

Passing a view **by value** copies the **descriptor** --- the pointer to
the origin's descriptor plus the bounds --- not the elements. The cost is
`O(1)`, the callee still views the caller's storage, and writes through
the view are visible to the caller. A `readonly view of T` is the same
`O(1)` copy but forbids writes through the holder. A `ref of view of T`
is a **compile error** (a view is already non-owning, and
references to views are rejected); passing a view itself to a view
parameter is the direct form. The `O(1)` pass is the benefit; the aliasing
--- a by-value parameter writing through into the caller's data --- is the
cost, and it is stated here rather than hidden behind a materialising copy.

```lale
var data as array of i32 = [10, 20, 30, 40, 50]
var mid as view of array of i32 = data[2 to 4]      // view of elements 2..4

// by value: `xs` is a copy of the descriptor; it still views data[2..4]
fn sum_view(xs as view of array of i32) returns i32
    var total as i32 = 0
    loop var i as u64 from 1 to xs.elements
        total = total + xs[i]
    end loop
    return total
end fn

// by value: writes through the view are visible to the caller
fn bump(xs as view of array of i32) returns nothing
    loop var i as u64 from 1 to xs.elements
        xs[i] = xs[i] + 1                  // writes into `data`
    end loop
end fn

// read-only: the same O(1) descriptor copy, no writes through the holder
fn sum_readonly(xs as readonly view of array of i32) returns i32
    ...
end fn
```

| Parameter / type           | What the callee gets                                   | Cost | Mutates the caller's data? |
| -------------------------- | ------------------------------------------------------ | ---- | -------------------------- |
| `xs as view of T`          | a copy of the view descriptor                          | O(1) | yes, through the view      |
| `xs as readonly view of T` | a copy of the descriptor; no writes through the holder | O(1) | no (safe code)             |
| `xs as ref of view of T`   | **compile error** (`ref of view of T` is rejected)     | ---  | ---                        |

There is no `copy` annotation for a view parameter: copying the descriptor
already happens for a plain by-value view parameter, so `copy` would add
nothing and is rejected as a redundant annotation. A view is also **not** implicitly converted to an owning
`array of T` --- passing one to an `array of T` parameter is a compile
error. `copy of` is the call-site operator that materialises an owned
copy of a **reference** (§3.1.4); because a reference is always
whole-range, that is a copy, not a shape change. Whether `copy of`
should also materialise a **view** --- a sub-range, which is a shape
change, not a mere copy --- is deferred with the view layer. A
`readonly view` is the cheap read-only form; it ships with views
(§6.2).

#### 3.5.5 The escape rule, and lifetime across resize

The rules in this section govern **ranged views**, which are deferred
(§6.2). They are stated now so the 1.0.0 reference rules (§3.1.4) read as
the reference-only half of one non-owning design; the view-specific
guarantees below take effect only when the view layer ships. Until then,
only `ref` (§3.1.4) is available.

A view refers to the origin's storage. If the origin is a **local**
array, that storage is a stack slot, and the view dangles once the
function returns. The compiler forbids this, extending the existing
raw-pointer escape rule (`ARCHITECTURE.md §5.14`). Views start from the
**same conservative stance as references** (§3.1.4):

> A view **never escapes the function that creates or receives it**. A
> view of a local array, a global array, a by-value array parameter, a
> reference parameter, or a view parameter must not be **returned** or
> **stored in a global**.

Detection is **per-function and syntactic**: a view of a local array is
marked "references a local"; a view of an already-marked view inherits
the mark; and returning or globally storing a marked view is a compile
error.

```lale
// ❌ compile error: the view outlives its local origin
fn bad() returns view of array of i32
    var local as array of i32 = [1, 2, 3]
    return local[1 to 3]           // local's storage is a stack slot — dangles on return
end fn

// ❌ compile error (the initial, conservative rule): a view of a global does not escape
var g as array of i32 = [1, 2, 3]   // module-level array

fn not_yet() returns view of array of i32
    return g[1 to 2]                // rejected: a later grow/shrink/reassignment of g could invalidate it
end fn
```

This rule is a **boundary of the guarantee**, not a general proof of
view safety. In particular:

- A view of a **by-value array parameter** refers to a local copy, so
  it must not escape.
- A view of a **reference parameter** refers to the caller's storage,
  which the callee cannot see, so it must not escape --- the same
  compile error as returning a reference parameter (§3.1.4).
- A by-value **view parameter** likewise refers to the caller's
  storage and must not be returned or stored (§3.1.4).
- Passing a view _into_ a callee is allowed (the rule is
  per-function).

**A conservative start, with a recorded relaxation (option B2).** Views
adopt the reference's escape stance first, so both non-owning types have
**one** rule to learn: nothing escapes. The relaxation is additive, so
adopting it later cannot break an existing program. The principled
alternative --- kept here so the deferred view decision can reconsider
it --- is that a view **follows the origin's descriptor** (§3.5.3), whereas a
reference holds a _copy_ of it: a view of a **global** could therefore
safely escape, because a later `grow` reallocates the buffer and the
view re-reads the descriptor. `shrink` and reassignment still invalidate it,
so even under this alternative a view of a `ref` / view parameter may
not escape --- its origin is unverifiable across the call boundary.

**A non-owning access freezes its origin.** For a ranged view, growth is
safe (§3.5.3). Two operations are not: `shrink` (if it drops below the
view's `last`, the view points past the new end) and reassignment (the
descriptor slot is overwritten in place, so the view silently re-points).
The rule is tracked per array variable --- and, for the element-level
freeze, per element or field that owns a buffer --- whether a non-owning
access has been taken of it: a `taken` mark alongside `is_reassigned` /
`is_shared`. If set, `shrink` and reassignment of that array are
**compile errors** for a view; for a **reference**, `grow`, `shrink`,
and reassignment are all compile errors, because a reference holds a
descriptor copy (§3.1.4). The freeze is **structural** --- element writes
through the view, the reference, or the array itself remain allowed,
except that reassigning an element or field that owns a buffer (a nested
array, `text`, `binary`) is frozen while a reference to it lives
(§8.1.2). The reference half (arrays, `text`, `binary`) is **Lale
1.0.0**; the ranged-view half ships with this layer. The rule is
per-function and deliberately conservative (it also rejects the case
where the non-owning access is already dead); relaxing it later with
liveness analysis is additive. The **reference** half has no global case
in 1.0.0: references never escape (§3.1.4), so the freeze only has to hold
within the taking function. The **view** half is per-function only for
a local or parameter origin; a locally held view of a **mutable** global
can still be invalidated by a call that shrinks or reassigns that global
(§8.1.1), so views of mutable globals are not yet permitted unless global
stability is established. If the view layer later
adopts the global-escape relaxation (option B2), a view of a global can
escape and view-taking on a global becomes cross-function --- then the
rule must either forbid shrinking a global that has had a view taken
anywhere, or restrict views to non-global origins.

The freeze applies to the **root** array, not only to the sub-array
named in the access. Taking a reference or view of any part of a
multidimensional array --- `rows[i]`, or an `inline` field --- marks the
root (`m`) as `taken`: growing, shrinking, or reassigning `m`, and
(conservatively) resizing any row of `m`, while the access lives is a
compile error, because growth can move the element descriptor the access
depends on. Element writes that do not replace the referenced
array-valued element remain allowed; replacing it (`rows[1] = row`) is a
**compile error** under the element-level freeze (§8.1.2).

**Across a call (`ref of array`).** A `ref of array` parameter cannot
resize its array (§3.1.1), cannot resize an array-valued element reached
through it, cannot replace an element or field that owns its own buffer
(`grow m[1]`, `rows[1] = row`, `xs[i] = "new"` through a reference are
compile errors), and cannot replace the whole origin (§8.1.2). It can
only mutate non-replacing elements, which cannot invalidate a view. So
the per-function rule above extends across a call without extra analysis:
a callee cannot dangle the caller's view or reference.

#### 3.5.6 A view of a view; read-only views

`view of view of T` is **rejected when the view layer ships** (2.0.0) ---
a pure restriction, so allowing it later is additive and non-breaking. As
with the nested array spelling (§2.1.12), the rejection is made in semantic
analysis rather than in the grammar, so the diagnostic can name the fix:
the element of `view of` may not itself be a `view`.

There is likewise no way to get that promise **without a declaration**:
a plain `view` (or a writable reference) is writable. A **`readonly`**
reference (1.0.0) or `readonly` view (with the view layer) supplies it
--- it forbids writes through the holder while staying non-owning. What
remains deferred to 2.0.0 is merely _inferring_ read-only-ness without
the declaration (`ARCHITECTURE.md §5.14d`).

### 3.6 Fit with Lale's design principles

- **Language over Library.** Bounds-checked, deep-copying arrays with
  read-only `.elements` and `.dimensions` properties require compiler awareness --- a textbook fit.
  The resizing syntax (`grow` / `shrink` / `by`, §2.1.8) matches the
  "reads like the problem domain" criterion.
- **1-based indexing** is respected throughout.
- **Raw pointers only** (`ARCHITECTURE.md §5.14`): the descriptor's `ptr`
  field is a raw pointer; no typed pointers are introduced.
- **No implicit conversions** (`ARCHITECTURE.md §5.5`): `array of i32`
  being one type whatever the count makes "no coercion" literally
  true, and `inline` field access is materialisation, not a
  conversion.
- **A type contains no brackets** (§2.1.9): brackets keep their value
  roles --- indexing (`xs[i]`) and array literals (`[1, 2, 3]`, with `[]`
  the empty literal) --- so a reader tells a type from a value at a
  glance.
- **No type aliases** (`ARCHITECTURE.md §5.3`): `inline` is a
  field-only modifier, not an alias.
- **Complete initialisation** (`ARCHITECTURE.md §5.10`): the
  `grow`-initialiser count rule (§2.1.8) is consistent with it, and a
  declaration cannot mismatch its count at all, because the
  initialiser supplies it (§2.1.2).

Five deliberate, documented expansions of existing rules:

- **A declared `readonly` capability.** `readonly ref` /
  `readonly view` _declare_ that the holder may not write through the
  reference, whereas mutability is normally inferred from SSA ---
  **Single Static Assignment**, a program form in which each variable
  is assigned once, so the compiler can see exactly what changes ---
  not declared (`ARCHITECTURE.md §5.2`). Declaring it is justified
  because a **reference type's capability** is a property of the
  _handle_ --- there is no single function body to infer it from ---
  not a variable whose SSA the compiler can analyse. This is recorded
  as decided in §8.1.2.
- **Compiler-managed arrays.** Arrays extend the "compiler manages the
  heap" exception beyond `text` / `binary` (`ARCHITECTURE.md §5.14b`).
  Requiring `release` for every array would leak implementation
  details into user code, so the exception is widened deliberately.
- **Observable capacity, with invariants (rank 1).** On a rank-1
  array, `xs.capacity` is a read-only field with the guarantees
  `capacity >= elements`, `grow` never decreases it, and `shrink` never
  increases it. The exact capacity and growth factor remain
  unspecified. Rectangular arrays (rank greater than one) have no
  capacity (§2.1.7). This deliberately makes an allocation detail
  observable, so programs can reason about spare room without
  constraining the implementation.
- **Non-owning types alias by value --- the one carve-out to value
  semantics.** A **reference** (`ref of T`) or **view** (`view of T`) is a
  non-owning value over someone else's buffer. Passing one **by
  value** copies only its small descriptor (the reference value or the view
  descriptor), not the elements, so writes through it reach the origin's
  storage. This is the single exception to §3.1.1's "one variable can never
  silently change another": a non-owning value is _meant_ to be shared, and
  the aliasing is the point, not a surprise. Every owning value --- an array, a `text`, a
  `binary`, a struct --- still deep-copies.
- **New contextual keywords, and one new token shape.** The design
  adds `array`, `inline` (field-only), `ref` / `ref of` / `ref to`,
  `readonly`, `view` / `of` / `to`, `elements` / `by`, `dimension`,
  `grow` / `shrink`, and `C` (after `export`) --- all **contextual**, per
  Lale's no-reserved-words rule, so none of them becomes unusable as
  an identifier. (`may fail` would be a further contextual form, but
  it is deferred with the failure-recovery design, Annex B.) The rank
  prefix (`2D`, `3D`, ...) is a new token shape: the first digit-led
  token that is not a number (§2.1.12).

### 3.7 One array representation for vectors and matrices

Lale's specialised built-in vector and matrix data types are to be
**removed in favour of the array family**. A rank-1 array is the
representation for a vector; a rank-2 rectangular array is the
representation for a matrix. Higher-rank arrays use the same storage
model. There is no parallel vector or matrix storage type and no implicit
conversion to one. The mathematical operations previously available for
vector/matrix operands are provided directly for array operands, with
applicability determined by rank, shape, element type, and physical unit.

The semantic analyser checks every operation. It rejects an operation at
compile time when rank, type, shape or unit incompatibility is statically
known; otherwise the generated program checks runtime extents and fails
clearly if the operands do not fit. The operation uses the corresponding
scalar operation's type and unit rules for each element, with no implicit
numeric conversion. No implicit broadcasting is performed unless an
individual operation explicitly defines it.

The following are the core contracts for the existing vector operations
and the rectangular matrix operations in this proposal:

| Operation                                                                   | Array operands and required shape                                                                                              | Result and checks                                                                                                                                                                                         |
| --------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Component-wise unary operation                                              | Any rank supported by the corresponding scalar operator                                                                        | Same rank and dimensions; element operation determines result type and unit                                                                                                                               |
| Element-wise binary operation explicitly defined for arrays (`+`, `-`, `%`) | Same rank and identical dimensions; element types must satisfy the corresponding scalar operator                               | Same shape; scalar type and unit rules apply; mismatched shapes are rejected                                                                                                                              |
| Hadamard division, `a ⊘ b`                                                  | Two arrays of the same rank and identical dimensions with the same numeric element type                                        | Same shape; scalar division rules determine element type and unit; a zero divisor traps. `/` is scalar-only, so this is the only array-quotient spelling                                                  |
| Scalar-array multiplication, `s * a` or `a * s`                             | Scalar plus an array of any supported rank; element types must satisfy scalar multiplication rules                             | Same array shape; scalar multiplication rules determine element type and unit                                                                                                                             |
| Dot product, `u ⋅ v` or `dot(u, v)`                                         | Two rank-1 arrays with equal `.elements` and the same supported numeric element type                                           | Scalar carrying the product of the operands' units; two equal empty arrays give `0` in the product unit (for two `<m>` arrays, `<m²>`), since the unit comes from the operand types, not any element      |
| Cross product, `u ⨯ v` or `cross(u, v)`                                     | Two rank-1 numeric arrays, each with exactly 3 elements and the same supported numeric element type                            | Rank-1 result with 3 elements; units multiply. Length other than 3 is rejected statically when known, otherwise at runtime                                                                                |
| Matrix multiplication                                                       | Two rank-2 numeric rectangular arrays with left column extent equal to right row extent                                        | Rank-2 result with shape `(left rows, right columns)`; scalar multiplication and addition rules determine element type and units                                                                          |
| Matrix × vector                                                             | One rank-2 numeric rectangular array and one rank-1 numeric array with the matrix's column extent equal to the vector's length | Rank-1 result whose length is the matrix's row extent; scalar multiplication and addition rules determine element type and units                                                                          |
| `transpose`                                                                 | One rank-2 rectangular array                                                                                                   | Rank-2 result with the two extents swapped; element type and unit unchanged                                                                                                                               |
| `determinant`                                                               | One square rank-2 floating-point rectangular array (equal extents)                                                             | Scalar; the result unit is the element unit raised to the square extent `n` (dimensionless elements give a unitless result); see prose for the runtime-extent rule                                        |
| `inverse`                                                                   | One square rank-2 floating-point rectangular array (equal extents)                                                             | Rank-2 result with the same shape; a singular matrix returns `nothing`, so the result type is the optional form of the rank-2 floating-point array; the result unit is the reciprocal of the element unit |

The scalar operation `s ⋅ t` remains the existing scalar multiplication
operation and follows ordinary scalar type and unit rules; the array dot
product is the rank-1 operation in the table above.

Division follows the same explicit split. Scalars divide with `/` (or `÷`).
Two arrays divide **element-wise** only with `⊘` (U+2298 CIRCLED DIVISION
SLASH), the Hadamard division: each element of the left array is divided by the
matching element of the right one.
Plain `/` between two arrays is rejected, because matrix division is not a
standard operation and readers of MATLAB or Julia would take `a / b` for a
matrix solve; Lale exposes the inverse explicitly (`inverse(m)`) and keeps `*`
as the matrix product. There is no implicit broadcasting: both operands need
the same shape, checked at compile time when it is statically known and at run
time otherwise. Dividing an array by a scalar is written as multiplication by
the reciprocal, `a * (1 / s)`, because only `*` pairs a scalar with an array
and `⊘` requires two arrays.

These are array operations, not operations on a hidden vector/matrix
wrapper: the semantic analyser selects the rule from the operands' ranks,
element types, extents, and units. It checks every statically knowable
precondition at compile time. When an extent is only known at runtime,
the generated operation checks it before accessing payload elements or
committing a result; a failed check is a fatal runtime failure in 1.0.0
(Annex B), not a partially completed result.

For matrix multiplication, an inner dimension of zero is valid: multiplying
a matrix of shape `m × 0` by one of shape `0 × n` produces an `m × n`
matrix filled with the additive identity, zero, provided the result element
type supports the required numeric operations. The result's element unit
is the product of the operand element units, and each zero has that result
unit. The zero-element cases are not shape errors; the semantic analyser
still checks the dimensions that are required to match: the left second
extent must equal the right first extent, and zero is valid rather than
a wildcard. If either output extent is zero, the result is an empty
rectangular array retaining that output shape.

`transpose` and `determinant` follow the table above. `determinant` and
`inverse` are both defined only for square floating-point element types:
an integer matrix has no closed inverse in general, and the floating-point
elimination below is not applied to integers because Lale performs no
implicit numeric conversion. `inverse` returns the optional form of the
rank-2 floating-point
array: an invertible matrix yields a rank-2 result with the same shape,
and a singular matrix yields `nothing`. There is no trap on a singular
matrix; the caller inspects the optional result. A matrix is **singular**
exactly when elimination produces an exactly-zero pivot --- the same
operational test LAPACK's `DGETRF` / `DGETRI` use. The computed
determinant is **not** the test: a zero determinant can arise from
floating-point underflow for an invertible matrix (for example a diagonal
matrix of `1e-308` entries in `f64` has a representable inverse even
though its determinant underflows to zero). No tolerance is applied, and
a near-singular (ill-conditioned) matrix with non-zero pivots is **not**
detected in 1.0.0 (a documented limitation, matching LAPACK's default).
The interpreter and AOT backends must implement the same elimination
(partial pivoting): the pivot is the largest-magnitude entry in the
active column, and on an exact tie the **lowest row index** wins. If one
or more entries in the active column are **NaN**, the **lowest row index
containing NaN** is selected as the pivot --- IEEE comparisons with NaN
are false, so a magnitude scan that ignored NaN would silently skip it
and pivot on a finite entry; selecting the lowest NaN row makes NaN
propagate as early and predictably as possible. A NaN or infinite pivot
is not itself an "exactly zero" pivot, but singularity is decided by the
**complete** elimination: if any selected pivot is exactly zero, the
matrix is singular, even when another pivot or entry is non-finite. A
matrix containing NaN or infinity is therefore **not automatically**
non-singular --- for example `[[+∞, 0], [0, 0]]` is singular because its
second pivot is exactly zero, despite the first being infinite. NaN and
infinity are processed according to the specified IEEE 754 operations;
the resulting `determinant` / `inverse` values may be finite, infinite,
or NaN depending on the operations performed --- for example the inverse
of `diag(+∞, 1)` is the finite `diag(0, 1)`, because `1 ÷ +∞` is `0`.

Because singularity is defined operationally as an **exactly-zero pivot**
--- a floating-point value produced during elimination --- the
elimination itself must produce the exact same sequence of bits (be
**bit-deterministic**) across the two backends: the same operations in
the same order; **round-to-nearest-even** --- round to the nearest
representable value, breaking an exact halfway tie toward the even one,
which is IEEE 754's default rounding mode; no **fused multiply-add**
contraction --- merging `a × b + c` into one hardware step that rounds
once instead of twice --- unless both backends perform it identically; no
**extended precision** --- carrying intermediate results in registers
wider than the values' own width --- on one backend but not the other;
and **gradual underflow** --- keeping the tiny values just below the
normal range as reduced-precision _subnormals_ rather than rounding them
straight to zero (a mode called flush-to-zero or denormals-are-zero).
Otherwise two backends following the same pivot-selection rule could
compute slightly different pivot values and disagree on whether one is
exactly zero, so `inverse` would return `nothing` on one backend and a
matrix on the other. The two backends must therefore produce the same
pivot sequence, the same zero/non-zero classification, and the same final
`determinant` / `inverse` element bits; the earlier allowance of
bit-different final results is removed. This bit-identity applies to
**non-NaN** values: a corresponding NaN result agrees when both backends
produce NaN (per IEEE 754 `isNaN`), and its payload bits are not part of
the contract. The result elements carry the reciprocal of
the element unit, matching the determinant's unit handling. `inverse` and
`determinant` share the same factorization, so a singular matrix --- one
with an exactly-zero pivot --- has `determinant` zero, not an error;
otherwise `determinant` follows the documented floating-point arithmetic,
including possible underflow or overflow.

**Reference algorithm.** The elimination works through the matrix column
by column: in each column it picks the largest-magnitude entry as the
_pivot_, swaps rows to bring that pivot onto the diagonal, then uses it
to cancel every entry below. This classic method is **Gaussian
elimination with partial pivoting**, and its result _factors_ (splits)
the matrix into two triangular pieces --- a _lower-triangular_ `L` and an
_upper-triangular_ `U` --- an **LU factorization**. Once the matrix is in
this factored form, the determinant and inverse are read off by
**substitution** --- plugging the already-known values into the next
equation one at a time. This is the same algorithm LAPACK implements as
`DGETRF` (factorization) and `DGETRI` (inverse). Lale specifies its **own
implementation** of this algorithm; the reference to LAPACK is to the
**algorithm only** (public-domain mathematics, not copyrightable
expression), not to LAPACK's source code or documentation, and Lale's
backends are not required to match LAPACK's output bit-for-bit. The
bit-determinism contract is between Lale's own interpreter and AOT
backend, both of which implement the algorithm below in the stated
operation order.

```text
Canonical elimination for an n × n matrix A (1-based indices).

Factorization (partial-pivoting LU; decides singularity):
  swaps := 0
  for k := 1 to n:   // k = n checks the final diagonal pivot (elimination is a no-op there)
      // Pivot selection in column k.
      p := k
      for i := k to n:
          if A[i][k] is NaN: p := i; break      // lowest NaN row wins
      if A[p][k] is not NaN:
          for i := k+1 to n:
              if |A[i][k]| > |A[p][k]|: p := i  // largest magnitude; ties keep lowest row
      // Singularity: an exactly-zero pivot.
      if A[p][k] == 0 (exactly, no tolerance):
          singular := true; determinant := 0.0; inverse := nothing; stop
      // Swap row k with row p.
      if p != k:
          swap rows k and p
          swaps := swaps + 1
      // Eliminate below the pivot.
      for i := k+1 to n:
          A[i][k] := A[i][k] / A[k][k]          // multiplier, stored in the subdiagonal
          for j := k+1 to n:
              A[i][j] := A[i][j] - A[i][k] * A[k][j]

After factorization, the subdiagonal A[i][k] (i > k) holds the unit
lower-triangular factors; the diagonal and above hold U. The pivot record
(each swap of row k with row p) is retained.

Determinant (only when no zero pivot occurred):
  det := 1.0
  for k := 1 to n:
      det := det * A[k][k]                      // left-to-right, one rounding per multiply
  if swaps is odd: det := -det

Inverse (only when no zero pivot occurred). Solve A·X = I column by column:
  for j := 1 to n:
      b := the j-th unit vector; then apply the recorded row swaps to b in
           the order they occurred (swap b[k] and b[p] for each recorded (k, p))
      y[1] := b[1]                              // forward solve L·y = b
      for i := 2 to n:
          s := 0.0
          for k := 1 to i-1: s := s + A[i][k] * y[k]   // k ascending
          y[i] := b[i] - s
      for i := n down to 1:                     // backward solve U·x = y
          s := 0.0
          for k := i+1 to n: s := s + A[i][k] * x[k]   // k ascending
          x[i] := (y[i] - s) / A[i][i]
      column j of A⁻¹ is x
```

**Zero-by-zero square matrices.** Because zero extents are permitted, a
`0 × 0` rectangular array is a valid square matrix. Its `determinant` is
`1` --- the empty product, the multiplicative identity --- and it is
invertible: `inverse` of a `0 × 0` matrix returns the `0 × 0` matrix
itself (its own inverse), not `nothing`. This adopts the standard
empty-product convention, consistent with the empty-sum result for
matrix multiplication and the dot product.

**Determinant units and runtime extents.** The determinant of an
`n × n` matrix whose elements carry unit `U` has unit `Uⁿ`. Because
extents are runtime values (§2.1.12), `Uⁿ` is a static Lale unit only when
`n` is a compile-time constant. `determinant` therefore requires either
dimensionless elements (the result is unitless regardless of `n`) or a
statically-known square extent `n` (the result unit is the element unit
raised to that compile-time constant `n`). A unit-bearing determinant
whose square extent is a runtime value is a compile-time error; the
diagnostic names both fixes --- make the elements dimensionless, or make
the extent a compile-time constant. This keeps Lale's unit model static;
no runtime-dependent units are introduced for 1.0.0. Concretely, because
a function parameter's extent is always a runtime value (§2.1.1), a
unit-bearing `determinant` call cannot cross a function boundary in
1.0.0: a reusable `determinant` wrapper over unit-bearing matrices is
rejected, because its square extent is not statically visible at the
call site. This is the intended 1.0.0 trade-off --- runtime-dependent
units would be a larger design change.

A unit-bearing determinant of a runtime `0 × 0` matrix is, mathematically,
well-defined --- `U⁰` is dimensionless for any `U` --- but the uniform rule
rejects it anyway: an "unless the extent happens to be zero" exception
would make the result's unit depend on a runtime value. The over-rejection
is deliberate.

```text
ERROR: determinant of a unit-bearing matrix with a runtime extent
  `m` has element unit `<m>` and a square extent that is a runtime value
  The result unit would be `<m>ⁿ`, which is not a static Lale unit.
  Fixes: make the elements dimensionless, or make the extent a compile-time constant.
```

`transpose` builds a **new** compact result: a compact row-major block has
no strides, so the two extents cannot be swapped while keeping the same
payload. The source is preserved, and element deep-copy rules govern any
elements that own their own resources.

These contracts generalise the existing vector dot/cross product rules
without requiring fixed vector-length types. For example, the dot product
works for rank-1 arrays of any equal length; the cross product remains
restricted to three components. The element type and unit checks remain
those of the underlying scalar operations, and the array dimensions are
checked separately. This does **not** give `*` an automatic element-wise
meaning for two array operands: the existing rejection of plain vector
`*` (a rank-1 operand on either side) remains, and dot and cross retain
their dedicated operators. Matrix multiplication is the one deliberate
exception, and it is **not symmetric**:

- `matrix * matrix` (two rank-2 numeric rectangular arrays) is matrix ×
  matrix, valid when the left column extent equals the right row extent.
- `matrix * vector` (a rank-2 numeric rectangular array on the left and a
  rank-1 numeric array on the right) is matrix × vector, valid when the
  matrix's column extent equals the vector's length.
- `vector * matrix` (a rank-1 array on the left) is **rejected**; no
  implicit row-vector operation is defined.
- `vector * vector` (two rank-1 arrays) is **rejected**; use `dot` or
  `cross`.

A zero inner dimension uses the same empty-sum convention as the dot
product: a matrix of shape `m × 0` multiplied by an empty vector produces
a length-`m` vector of zeros (the additive identity) in the product of
the operand units, and a `0 × 0` matrix multiplied by an empty vector
produces a length-0 vector. `*` therefore never means an element-wise
product between two array operands; it denotes matrix multiplication for
these rank combinations only. For the same reason, `/` between two arrays is
rejected: the element-wise quotient has its own spelling, `⊘`, and a matrix
solve is written with `inverse`.

These matrix and component-wise contracts apply to **rectangular** arrays
only. A jagged `array of array of T` is a rank-1 array whose elements are
themselves arrays, so its outer shape is not a rectangular shape and it
does not satisfy a `2D array of T` operand contract. Because `array of
array of T` and `2D array of T` are distinct static types, a statically
typed jagged operand is always rejected at compile time; runtime shape
validation applies only to malformed descriptors at an ABI boundary, not
to a statically-typed jagged array. The diagnostic names the required
form with an example:

```text
ERROR: rectangular array expected in matrix multiplication
  `rows` has type `array of array of i32` (jagged), not `2D array of i32`
  Matrix `*` requires contiguous rectangular operands whose shape is known
  (e.g. `var m as 2D array of i32 = [[1, 2], [3, 4]]`), because its shape
  contract is `m × n` times `n × p`, checked against each extent.
  Use `array of array of T` only when rows genuinely differ in length;
  for matrix arithmetic, declare the operand as `2D array of T`.
```

The rank and shape contract above is normative and must not depend on a
dedicated matrix type. An operation that has not yet been given a precise
rank, shape, element-type, and unit contract must not be silently
removed: it belongs in the vector/matrix operation migration audit
(§4.2.8) before the specialised types it replaces are deleted.

This means a `2D array of f64` is the matrix representation, not a
wrapper around a separate matrix type. The operator audit, literal
migration, ABI migration, and existing-program migration remain
necessary, but they are implementation and compatibility work for the
array replacement, not a reason to retain parallel built-in storage
models indefinitely. The specialised vector/matrix type forms are removed
with this design's array implementation; their supported operations are
migrated to array-aware operations with the checks above.

## 4. Implementation boundary

> **Status (2026-11-22):** this section is the historical gap list that drove the
> implementation. All items except the ranged-view layer and `may fail` are
> implemented; §8 records the settled decisions and their rationale.

### 4.1 Implementation gaps

The items below are **not independent**; they should land roughly in
dependency order: the `is_array_type` predicate rewrite first (it gates
nearly every type check), then the type system and descriptor/ABI
changes, then the semantic checks (root freeze before element-level
freeze; `readonly` variance after `ref of T` is in the predicates), then
FFI boundary work, then the vector/matrix operator migration, and last
the `C` modifier. In particular, `grow` / `shrink` must not land before
the freeze-tracking pass that makes them reference-safe.

- **Struct layout.** `inline array of T of n elements` claims
  byte-for-byte C compatibility, but the interpreter does not yet
  model struct field offsets and sizes:
  `MemoryManager::compute_type_size` hardcodes structs to 64 bytes and
  `IrType::size_bytes()` returns `None` for a struct. This is the
  largest implementation gap for the inline feature.
- **IR / ABI rewrite.** The dynamic array replaces the `[N x T]`
  inline representation in the IR type enum, the **serialisation**
  format (the stored form in which the IR is written out and read
  back), the interpreter's memory manager, and the ABI spec. This is
  substantial work, not a tweak.
- **Constant folding to static.** A global array's initialiser ---
  including nested buffers and `text` / `binary` bytes --- must be
  emitted as static data so module load performs no allocation (§2.1.6,
  §8.1.2). Text literals already work this way (`ConstString`); arrays
  and nested values need the same treatment.
- **FFI boundary checks.** The boundary is explicit (§4.2.5): the
  compiler type-checks the passed pointer and count, and follows
  `lale.md`'s unit rule --- a mismatch against a **declared** unit is
  an error, while a unit-carrying argument passed to a **unitless**
  imported parameter produces a warning (the foreign side cannot
  declare or check a unit). No automatic array-to-parameter expansion
  is performed. Needs platform tests.
- **Array-type predicates.** The compiler recognizes arrays with
  `contains('[')` / `starts_with('[')` in at least ten places (the
  `count` field's validity and unit, `compute_type_size`, type
  compatibility, `get_type_category`, binary operand checks). The new
  spelling has no brackets, so these must be replaced by a structural
  `is_array_type` check; otherwise `array of T` is silently treated as
  a non-array. After the rewrite, a grep of the compiler for
  `contains('[')` / `starts_with('[')` is a **merged-pull-request
  checklist item**: this is the one gap where a silent miss produces
  wrong compilation rather than a loud failure.
- **Read-only descriptor fields.** `text`'s `ptr` / `bytes` / `chars`
  are assignable today (`s.ptr = p` is accepted; the fields are not
  `private`). The read-only rule (§3.1.4, §6.1.1) needs a
  semantic-analysis check for the `text` / `binary` and array descriptor
  fields.
- **Element-level freeze.** Semantic analysis must track a `taken`
  mark per element or field that owns a buffer (a nested array,
  `text`, `binary`) and reject reassignment while a reference to it
  lives (§8.1.2). The root-freeze mark covers the descriptor-moving case;
  the element mark covers the buffer-replacement case.
- **Reference-origin validation.** Semantic analysis must reject a
  `ref to` whose operand is not an addressable, stable storage location
  --- variables, stored fields, and supported stored array subobjects
  are valid origins; rvalue temporaries, function results, and array
  literals are rejected (§3.1.4).
- **Global-reference eligibility.** Taking a reference to a
  module-private global requires the **whole-module** scan of §3.1.4 /
  §8.1.2: the compiler must verify that no function can resize or replace
  the referenced storage (or a nested subobject reachable through it).
  This is separate from the per-function freeze checks and from
  reference-origin validation.
- **FFI unit warning.** Unit checking currently runs only for
  parameters that declare a unit. An imported parameter that declares
  **no** unit therefore accepts a unit-carrying argument silently; add
  the warning described in §4.2.5. A mismatch against an imported
  parameter that **does** declare a unit is an error, per `lale.md`.
- **Views and their rules.** Deferred with the ranged-view layer (§3.5)
  --- the view type, the escape rule, and the freeze tracking.
- **Recoverable allocation failure (`may fail`).** Deferred (Annex B,
  §6.2); 1.0.0 aborts on failure, so there is nothing to implement here
  for this proposal.
- **Vector/matrix operator migration.** Remove the specialised `vec2` /
  `vec3` / `vec4` and matrix types from the grammar and type system, and
  migrate their literals and constructors to the array forms. Implement
  the array-aware operations of §3.7 --- component-wise unary and binary
  operations, dot and cross products, matrix × matrix, matrix × vector,
  `transpose`, `determinant`, and `inverse` --- in the interpreter and
  the future AOT backends, with identical contracts. Add static and
  runtime shape-check tests covering zero extents, empty operands, and
  physical units.
- **The `C` modifier** --- the export grammar, and making an
  `export C fn` symbol a plain C name.

### 4.2 Specification changes (applied with acceptance)

These changes to the companion documents were applied when the design was
accepted (2026-11-27). They are kept here as the record of what changed and why.

#### 4.2.1 `ARCHITECTURE.md §5.2` --- add a `#### Declared capabilities` subsection

After the existing `#### Rationale` paragraph, insert:

```markdown
#### Declared capabilities

The "infer, don't declare" rule concerns the mutability of **variables**, which
SSA makes inferable. A **reference or view whose capability is read-only** is a
different axis: its read-only-ness is a property of the _handle_, recorded in
the type, and there is no function body from which to infer it — an FFI
signature, a struct field, a stored reference, or a separately compiled
function's parameter. Lale therefore admits a single declared capability
modifier, `readonly`, on a `ref of T` / `view of T` type.

`readonly` denies _writes through the holder_; it is not an immutability
guarantee. The referenced data may still change through the owner, another
(writable) reference, or — at a C FFI boundary — the foreign side, which the
compiler cannot constrain. It must not be treated as licence to optimise
assuming the buffer is stable (only a deep copy gives that guarantee).
```

#### 4.2.2 `ARCHITECTURE.md §5.14d` --- amend the read-only-reference note

Rename the subsection (currently
`#### Deferred to 2.0.0 — read-only reference`) to
`#### Read-only references`, then replace its body. Replace:

```markdown
Rather than add a `const ref` keyword (rejected in §5.2: constness is inferred
from SSA, not declared), a future read-only reference is **compiler-inferred**:
a `ref of T` parameter that is never written is treated as read-only, for
optimization and possibly a lint.
```

with:

```markdown
A read-only reference is **declared** with the `readonly` capability modifier
(§5.2's "Declared capabilities"), because a reference's capability is a property
of the reference variable and cannot be inferred. Independently, the compiler may still
**infer** that a `ref of T` parameter is never written and treat it as read-only
for optimization and possibly a lint — an optimization, not a language
guarantee, and one that does not need the `readonly` spelling.
```

#### 4.2.3 `ABI_SPECIFICATION.md §2` --- type layout

Replace the array row with two rows:

| Type                                           | Size / alignment                                                                                 |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `array of T` (rank 1)                          | 32 bytes --- `{ ptr, rank, count, capacity }`, 8-byte aligned; `count` is exposed as `.elements` |
| `2D array of T` / higher ranks                 | rank-dependent descriptor: `{ ptr, rank, count_i × rank }`, 8-byte aligned                       |
| `inline array of T of n elements` (field-only) | `n * sizeof(T)` contiguous bytes, alignment of `T`                                               |

#### 4.2.4 `ABI_SPECIFICATION.md` --- new `§3.2`, the dynamic array

The canonical language-level layout is §6.1.1; this section is the ABI
target and must not drift from it.

```text
array of T       = { ptr: pointer, rank: u64, count: u64, capacity: u64 }
2D array of T    = { ptr: pointer, rank: u64, count_1: u64, count_2: u64 }
rD array of T    = { ptr: pointer, rank: u64, count_1: u64, ..., count_r: u64 }
```

- For rank 1, layout is `ptr` at offset 0, `rank` at offset 8,
  `count` at offset 16, `capacity` at offset 24 (32 bytes). For rank
  `r > 1`, the descriptor contains the rank and `r` per-dimension counts
  (no capacities). Exact offsets and padding are fixed by rank and
  specified by the ABI. The stored rank must agree with the static type;
  a mismatched rank is rejected at any boundary that accepts a Lale array
  descriptor, including a Lale-ABI call across compiled-module boundaries.
  The documented C ABI in §4.2.5 passes a data pointer and scalar counts,
  not this descriptor, so that interface does not receive or validate the
  stored rank field. Rank is never dynamically changed.
- `count_i` is the live size of dimension `i`. `.elements` is zero when
  any extent is zero; otherwise it is the product of all `count_i` values.
  `.dimensions` returns those values in a new, independent rank-1 array,
  so `.dimensions[i]` is `count_i`. The runtime checks for zero extents
  before multiplying, then checks nonzero products and byte sizes for
  overflow. The buffer
  holds exactly `product(count_i)` element slots in compact row-major
  order, so `ptr` exposes a dense C-compatible block. All count fields
  use element-count units where applicable; units do not affect layout.
- A rectangular array has **no spare capacity**: resizing any
  dimension to a nonzero-product shape allocates a fresh compact
  row-major buffer, moves surviving elements into their corresponding
  indices, destructs dropped elements, and releases the old buffer only
  after the transfer is safe. A zero-product result has a null `ptr` and
  no payload allocation. Allocation failure follows Annex B; the old
  value must not be corrupted before the fatal abort.
- An `array of T` **owns** its buffer (compiler-managed, freed at
  scope exit).
- A `ref of array of T` to a descriptorless origin (an `inline` field or
  an FFI `ref` result) is non-owning. For rank 1, `capacity = count` is
  synthetic metadata, not a claim about the foreign allocator's true
  allocation. A zero-count reference therefore preserves the origin
  pointer verbatim (the runtime does not null it) even though its capacity
  is zero; the owning-array null-pointer invariant does not apply. A
  reference cannot resize.
- A `ref to` an owning rank-1 array copies the origin's descriptor, so
  its `capacity` is the origin's capacity (which may exceed `count`);
  the reference still cannot grow. A `ref to` a rectangular array
  copies its counts (there is no capacity to copy).
- A `ref of text` / `ref of binary` reuses the `text` / `binary`
  descriptor of §4.2.3 unchanged --- `{ ptr, bytes, chars }` /
  `{ ptr, bytes }`; there is no array-style `capacity` field.
- An `inline array of T of n elements` field has **no** descriptor: its
  elements are inline bytes, and field access yields a reference.
- Descriptor fields are **read-only** from source code. For rank 1,
  `capacity >= elements`, `grow` never decreases it, and `shrink` never
  increases it. Rectangular arrays (rank greater than one) have no
  capacity and therefore no capacity invariant. Descriptor layout is
  fixed for each rank so independently compiled Lale modules agree.

#### 4.2.5 `ABI_SPECIFICATION.md §4` --- FFI boundary (two layers)

The boundary is specified in two layers, not as an automatic conversion:

1. **Lale's internal representation** --- the array descriptor (§4.2.4).
2. **The declared foreign signature** --- the actual C parameters and
   return type, as written in the `import fn signature` / `export C fn`
   declaration.

The **export-C type set** is stated normatively in §3.3, not repeated here;
`ABI_SPECIFICATION.md §4` fixes the layout of those types and points back at
§3.3. The import direction keeps its own mapping and the `ref` / `copy` return
contracts below.

There is no third "marshalling" layer --- no automatic machinery that
converts a Lale value into a different foreign form --- that expands one
Lale argument into several C parameters. The programmer passes each
foreign parameter explicitly:

```lale
import fn signature c_sum(data as pointer, count as u64) returns i32

var xs as array of i32 = [10, 20, 30]
write c_sum(xs.ptr, xs.elements)
```

The ordinary argument-count and type rules then apply; a call that tries
to pass the array in place of both declared parameters is an arity
error, not a hidden expansion. `xs.ptr` is the address of the element
buffer and `xs.elements` is its element count. This is the same idiom as
`s.ptr, s.bytes` for `text` and `b.ptr, b.bytes` for `binary`.

**Units at the boundary.** `xs.elements` carries `<elements>`. Unit
checking follows `lale.md`: a mismatch against a **declared** unit is an
**error**, whether the function is defined in Lale or imported. A C
count parameter normally declares no unit, so there is no declared unit
to mismatch; in that case the compiler emits a **warning** that a
unit-carrying value is passed to a unitless foreign parameter, because
the foreign side cannot check it. The same warning applies to
`text.bytes` (`<bytes>`) and `binary.bytes` when passed to unitless C
parameters. If the binding author wants a checked contract, they write
the unit in the import signature (`count as u64 in <elements>`), and a
mismatch then becomes an error like any other declared-unit mismatch.

```text
WARNING: unit-carrying value passed to a unitless foreign parameter
  `xs.elements` has unit `<elements>`; parameter `count` of `c_sum` declares no unit
  The foreign side cannot check a unit, so this mismatch is not enforced.
  To enforce it, declare the unit in the import signature:
    import fn signature c_sum(data as pointer, count as u64 in <elements>) returns i32
```

The reverse direction is not a C return type at all:
`returns ref of array of i32 of n elements` is an **FFI descriptor**
(reference + count binding). The same shape serves the other
count-carrying types: `returns ref of binary of n bytes`,
`returns copy binary of n bytes`, `returns ref of text of n chars`, and
`returns copy text of n chars` (§3.3.2).

A **rectangular** array is returned the same way, with the descriptor
naming each extent in row-major order. This is supported in 1.0.0:

```lale
// C: const double* lib_matrix(size_t rows, size_t cols);   // library-owned; caller must not free
import fn signature lib_matrix(rows as u64, cols as u64) returns readonly ref of 2D array of f64 of rows by cols elements

var m as readonly ref of 2D array of f64 = lib_matrix(2 as u64, 3 as u64)   // non-owning, read-only; extents 2 × 3
write m[1][2]

// C: double* lib_alloc_matrix(size_t rows, size_t cols);   // library-allocated; caller releases with lib_free
import fn signature lib_alloc_matrix(rows as u64, cols as u64) returns ref of 2D array of f64 of rows by cols elements

var n as ref of 2D array of f64 = lib_alloc_matrix(2 as u64, 3 as u64)   // non-owning reference; extents 2 × 3
lib_free(n.ptr)                                                           // the program frees the ORIGINAL with the library's deallocator
```

The Lale side receives a rectangular array whose `.dimensions` is
`[rows, cols]`. A zero extent is permitted and produces a zero-product
shape with a null payload pointer (§2.1.7, §2.1.3); the C side must still
guard on the extents before dereferencing. For a zero-product rectangular
result the foreign function **must return null** and must **not** leave
an allocation for the caller to release: Lale sets the descriptor's `ptr`
to null whenever an extent is zero (§2.1.7), so a non-null returned pointer
would be lost and could never be released through the library's
deallocator.

A `type` with `inline array of T of n elements` fields has a
C-compatible layout (inline bytes) and needs no conversion on either
side --- but "C-compatible" means its layout, field types, and calling
convention must all match the foreign declaration; it is not
automatically safe across every boundary. These conversions should not
be described as universal ABI compatibility until the mappings are
defined and **tested for the target ABI**.

**The supported 1.0.0 baseline (concrete).** To keep the boundary
predictable, 1.0.0 supports:

- a declared **pointer parameter** ← the array's `ptr`;
- a separate declared **count parameter** ← the array's element count
  (`xs.elements`), using the exact integer type written in the foreign
  signature (in 1.0.0, `u64` --- C's `size_t` on 64-bit hosts);
- a **zero-element rank-1 array** ← its pointer (null when
  `capacity == 0`) and count `0`; after a `shrink` it may retain a
  non-null buffer when `capacity > 0`. A **zero-element rectangular
  array** has a null pointer whenever any extent is zero. In either case,
  the C side must guard on the element count before dereferencing the
  pointer; Lale does not promise a non-null pointer for zero elements (§2.1.3);
- a **struct with `inline array of T of n elements` fields** ← its
  inline bytes, only when the layout, field types, and calling
  convention match the declared C type;
- an **array return** ← only through an explicit FFI descriptor
  (`returns ref of array of i32 of n elements` /
  `returns copy array of i32 of n elements`), never a bare C return
  type;
- a **text / binary return** ← `returns ref of text of n chars` /
  `returns ref of binary of n bytes` (non-owning), or
  `returns copy text of n chars` / `returns copy binary of n bytes` (a
  Lale-owned deep copy). The `copy` restriction of §3.3.2 applies. A
  `text` return scans for the null terminator and is for trusted sources
  only; for untrusted data, prefer `binary of n bytes` (§3.3.2);
- a **read-only reference return** ←
  `returns readonly ref of array of i32 of n elements`,
  `returns readonly ref of text of n chars`, or
  `returns readonly ref of binary of n bytes` --- the same descriptor as
  the mutable reference, with writes through it forbidden (§3.1.4,
  §3.3.3).

For a rank-prefixed rectangular array, `m.ptr` addresses the contiguous
row-major `T` block of `m.elements * sizeof(T)` bytes, with no spare
capacity (§2.1.7). The total element count alone does not preserve a
zero-sized shape: if the C API needs to distinguish shapes such as
`3 × 0` and `0 × 5`, the binding must pass the individual values in
`m.dimensions` separately. The `.dimensions` property itself is a Lale
array value; the binding passes the required scalar extents explicitly.
After any successful resize, the buffer is reallocated and the live
elements are copied into a new compact C-style rectangular block, so
`m.ptr` again exposes the current shape. For a jagged
`array of array of T`, the outer buffer contains row descriptors and is
not a flat `T` buffer.

A plain `export fn` --- a **Lale-ABI** export --- may declare
`array of T` parameters and returns; those are called by other Lale
modules, not by C. A **C-ABI** export (`export C fn`) must use
C-compatible types only. Everything else --- a bare-pointer parameter, a
`{ptr, len}` struct, a library descriptor --- needs its own explicit
rule before it is supported.

#### 4.2.6 `ARCHITECTURE.md §4.7` --- IR serialisation

- Add a dynamic-array `ir_type` form (the Lale source spelling is
  settled as `array of T`, §2.1.9).
- `[N x T]` is retained, now denoting the `inline` field type
  (field-only).
- The IR spelling is **`array<i32>`** --- the source's `array of i32`
  written in the IR's existing parametric convention, matching
  `ptr<T>`. The rank-1 layout is the 32-byte
  `{ ptr, rank, count, capacity }` descriptor of §4.2.4; the spelling is
  only how the type is written in the serialised IR. A rank-prefixed form
  (`2D array<i32>` and up) carries the rank and per-dimension counts,
  with no capacities (§4.2.4).

#### 4.2.7 `lale.md`

- Document the array type: 1-based indexing, complete initialisation,
  `.elements`, `.dimensions`, units, `grow` / `shrink`, and the
  value-semantics rules.
- Document array division: `⊘` is the element-wise (Hadamard) quotient of two
  identically shaped arrays; `/` is scalar-only, because Lale has no matrix
  division, and dividing an array by a scalar is written as multiplication by
  the reciprocal (§3.7).
- Document the read-only source properties --- `ptr`, `rank`, `.elements`,
  `.dimensions`, and `.capacity` for a rank-1 array (`ptr`, `rank`,
  `.elements`, and `.dimensions` for a rectangular array, with no
  capacity); `ptr`, `bytes`, `chars` for `text`; `ptr`, `bytes` for
  `binary` --- and the rank-1 capacity
  invariants (`capacity >= elements`; `grow` never decreases it; `shrink`
  never increases it).
- Document that a reference to a local `text` / `binary` follows the
  same escape and freeze rules as an array (§3.1.4).
- Document the **escape rule** for references: a reference never
  escapes the function that creates or receives it --- a reference to a
  local or a global of any value type, or a reference parameter, must not
  be returned or stored in a global (§3.1.4, §3.5.5). (Views follow
  §3.5.5.)
- Document that a global array's **constant initialiser folds to
  static storage**, including nested buffers and `text` / `binary`
  bytes, so module load performs no runtime allocation (§2.1.6).
- Update **Parameter Passing** for arrays: every parameter is by value
  (LDP-0012; no `ref` pass mode); a `ref of array` parameter mutates
  elements only (no resizing, no replacing an owned-buffer element, no
  whole-origin replacement); `copy` is the copy-acknowledgement
  annotation; and the definition-site warning fires for an array
  parameter copied at every call (§3.1.1).
  Document `value at r` read/write and the general reference coverage.
  Document that `ref to "literal"` yields a `readonly ref of text`.
  Update the stdlib signatures that currently take `ref path as text` to
  `readonly ref of text` where they only read.
- Add a **note for experienced programmers** that a by-value
  **reference or view** parameter --- `ref of T` or, later, `view of T` ---
  copies only the descriptor (the reference value or the view descriptor),
  not the elements, so writes through it are visible to the caller (§3.1.4, §3.5.4, §3.6). This is the
  single most surprising rule in the design for anyone arriving from
  value-semantics intuition or from Python/Ruby, where "slice" means a
  copy.
- Add a **note for experienced programmers** on the matrix-multiplication
  spelling: `*` between two rank-2 rectangular arrays is matrix
  multiplication, and `matrix * vector` is valid, but `vector * matrix`
  (a rank-1 array on the left) is **rejected** --- no implicit
  row-vector operation exists, unlike NumPy where a 1-D array broadcasts
  as a row or column. Use `dot` / `cross` for vectors, or reshape
  explicitly (§3.7).
- Document **binding**: `var a as array of i32 = f()` moves the call's
  rvalue; `var a as array of i32 = b` and `= m[1]` copy (§3.1.2).
- Document the array **type notation** (§2.1.9--§2.1.13): `array of T`,
  the rank prefix, the extent clause, and the count idiom. Today
  `lale.md` documents only the bracketed spellings.
- Rewrite the existing array examples: `i32[10]` → `array of i32`;
  `i32[1000]` with a fill → `array of i32 of 10 elements filled with 42`
  (the uniform fill is the extent clause plus `filled with`, §4.2.13);
  `unsafe decl buffer as i32[1000]` →
  `unsafe decl buffer as array of i32 of 1000 elements`; the
  diagnostic `length=5` / `count=5` → `elements=5` (§4.2.13, §4.2.14).
- Fix the operator table: `count of` is **removed** in favour of the
  array's read-only `.elements` and `.dimensions` properties (`count`
  remains an ABI field name; `t.chars` / `t.bytes` for `text`, `b.bytes`
  for `binary`). `#size of` becomes the runtime
  `size of` returning `u64 in <bytes>`; document the semantic change
  (§2.1.13, §4.2.14).
- Document `inline` fields and the rendering rules.
- Update the **C FFI** section: an array crosses C as `ptr` + `count`,
  never as one argument; an array / `text` / `binary` return uses a
  `ref` / `copy` / `readonly ref` descriptor with an extent clause
  (`of n elements` / `of n bytes` / `of n chars`) (§3.3.2, §4.2.5).
- Add a **Views** subsection when the ranged-view layer lands (§3.5) ---
  including the code-point indexing rule for `text`.
- Add a **note for experienced programmers** on why Lale writes
  **`readonly`** where they expect `const`. The point is not a design
  principle but the **absent guarantee**: `readonly` promises only
  that _the holder may not write through this reference_ --- it does
  **not** promise that the data is constant, because the owner,
  another (writable) reference, or a foreign library can still change
  it. `const` would suggest an immutability Lale cannot deliver;
  `readonly` names the permission that is withheld.

#### 4.2.8 Migration audit --- vector/matrix operations, `roadmap.md`, and `TODO.md`

Before the specialised vector and matrix types are removed, inventory every
operation currently attached to them in `ARCHITECTURE.md §5.20`, the
compiler, examples, and tests. For each operation, record its operand
rank, extent constraints, element-type requirements, physical-unit rules,
operator spelling, and whether a failed shape check is static or runtime.
Migrate every supported operation to array operands; do not silently drop
an existing operation because its old signature mentioned `vec2`, `vec3`,
`vec4`, or a matrix type. The contracts in §3.7 are the minimum semantic
requirements. In particular, preserve dot and cross products, scalar-array
operations, matrix × matrix, matrix × vector, `transpose`, `determinant`,
and `inverse` with the shape checks in §3.7; retain the existing rule
that plain `*` between two vector operands is not an implicit dot, cross,
or component-wise product, with matrix multiplication as the one deliberate
exception, spelled `*` between two rank-2 numeric rectangular arrays
(matrix × matrix) and between a rank-2 numeric rectangular array and a
rank-1 numeric array (matrix × vector). `inverse` returns the optional
form of the rank-2 floating-point array: `nothing` on a singular matrix. Update `ARCHITECTURE.md §5.20` and `lale.md` to
remove the obsolete specialised type forms and document the replacement
array-aware operators.

`[T-009]` (built-in `matN` / `matNxM` types) is superseded by this design:
there is no separate matrix type, so the item is retired rather than
implemented, and its operations migrate to the array-aware forms above.
`roadmap.md §3.2 item 11` (Matrix types) is removed or reworded to point
at §3.7. `roadmap.md §3.2 row 16` and `TODO.md [T-038]` also describe
the rank-1-only array model and must be brought into line with this
design.

For the Option B reference change, check and update these tracker entries
together with the implementation: `roadmap.md` §3.2 row 16 (now cites
LDP-0013 rather than LDP-0003; mention `ref of T` for all value types,
`value at`, and no pass modes), §3.2 rows 4/9/10/17 (citations that named
LDP-0003 move to LDP-0013 on supersession), §3.3 item 8 (a never-written `ref` parameter becomes a never-written
`ref of T` parameter) and item 10
(ranged views cite LDP-0013); `TODO.md` `[T-038]` (whole-range references
and implementation tracking), `[T-058]` (a write through a reference or
field), the optional-scalar reference-parameter wrap test/note (now a
storage-reference/`value at` target), and the array-seed alias check that
names a `ref` argument (now a `ref to` argument). Update `AGENTS.md`,
`doc/lale.md`, and `doc/ARCHITECTURE.md` as listed in LDP-0012 and §4.2.7.

This reconciliation is **not** done at sign-off: it lands **with the
implementation change**, for the same reason as §4.2.15 --- retiring
`TODO.md` items and rewording `roadmap.md` while the old grammar still
works would leave the trackers describing neither state.

#### 4.2.9 `ARCHITECTURE.md` --- add a terminology note: "reference", not "borrow"

Add a short note in the language-design-decisions part (for example
beside §5.14's pointer rules) explaining why Lale avoids the established
word **borrow**:

```markdown
#### Why "reference", not "borrow"

Other languages call non-owning access _borrowing_ — temporarily taking something that
belongs to someone else. The metaphor is vivid, but it is a **possession** word used for a
**permission** idea, and it misdescribes Lale's semantics.

Picture the everyday case: a physical book. When a book is lent, it leaves the owner's hands — the
owner cannot read it while it is out. But a _shared_ reference does no such thing: several readers —
**including the owner** — keep reading, and only writing is excluded. And even an _exclusive_
reference does not transfer the book: the owner still owns it and gets it back.

So the accurate picture is not "the book is gone" but "**my rights to it are temporarily reduced**":
many readers and no writer, or one writer and no other reader. Lale therefore names the concept
**reference** (`ref of T`, `ref to x`); _borrow_ is reserved for descriptions of other
languages and is never used as the name of the thing in Lale documents. Where a holder is denied writes, Lale says **`readonly`**,
naming the permission that is withheld rather than a property of the data.
```

#### 4.2.10 `ARCHITECTURE.md §5.20` --- state the `of` rule once, for the family

Update the existing vector-specific grammar section, removing the obsolete
vector constructor grammar and replacing it with the general type-constructor family:

```markdown
#### The `X of T` constructor family

`of` is part of a **two-word constructor** — `array of T`, `ref of T`, and `view of T` —
and each constructor takes a **type** as its argument. Chained forms therefore nest to the right by
construction (`ref of array of i32` is `ref of (array of i32)`) and need no associativity rule. The
specialised `vec2 of T`, `vec3 of T`, `vec4 of T`, and matrix type constructors are removed in favour
of rank-1 and rank-prefixed arrays (§3.7).
```

Update `ARCHITECTURE.md §5.20` and `lale.md` to remove the vector-specific
`of` constructor grammar and document the remaining type-constructor family.

#### 4.2.11 Grammar (`src/grammar/lale.pest`) --- the new syntax

The 1.0.0 array surface is not only `array of T`; the grammar needs
every form this proposal introduces. The branch already carries the
array-type and extent rules; the rest is still to add.

- Add `array_type` --- `array of T`, plus the rank prefix `2D` / `3D`
  / ..., as a `type_name` alternative. (Already on the branch.)
- Remove the bracketed array type spellings `i32[5]` and `[i32]` from
  `type_name` **with the implementation** (§4.2.15). `arr_index` keeps
  indexing and array-literal roles, with `[]` the empty literal and
  `[0]` a one-element zero array.
- Add the **extent clause** `of N elements` (`of 5 by 3 elements` for
  more than one dimension), with a word-boundary guard on `elements`.
  The same clause admits `of n bytes` for
  `returns ref of binary of n bytes` and `of n chars` for
  `returns ref of text of n chars` (§3.3.2); both suffix words need the
  same guard. (Already on the branch.)
- Add `inline` as a **field-only** type modifier in `type_field`. The
  form is `values as inline array of i32 of 3 elements`. It must be
  rejected in a `var`, a parameter, and a return type (§3.2.1). The
  grammar may parse it in those positions and let semantic analysis
  reject it with a clear message, or restrict the production to
  `type_field`.
- Add `ref of T` and `view of T` as `type_name` alternatives, and
  `readonly` as an optional prefix on either. `view of T` parses even
  though the view layer is deferred, so semantic analysis can report
  "not implemented yet" rather than a syntax error.
- Add `ref to x` as an expression form (the value side of a
  reference). There is no `ref` parameter modifier to disambiguate
  (LDP-0012); `ref to` is a unary prefix operator, and the grammar's
  parameter production carries only the optional `copy` annotation.
- Add `copy of x` as an expression form --- the value side of the
  reverse direction (`ref to` makes a reference; `copy of` makes an
  owned copy). It is distinguishable from the `copy` parameter
  annotation (`copy xs as T`, a bare `copy` in a parameter list) and
  from the `X of T` type family, because `copy of` is followed by an
  **expression**, not a type (like `size of`, §4.2.14).
- Add `value at x` as a safe reference read expression and
  `value at x = v` as a reference-write statement, distinct from the raw
  `unsafe value at p` form. The reference target may be followed by
  `.field` / `[index]` projections.
- Remove the `ref` alternative from `fn_parameter`; `copy` remains an
  optional annotation (`fn_parameter = { (kw_copy ~ ms_ln)? ~ name ~ kw_as ~
type_name … }`).
- Extend `return_type` for an `import fn signature`: an optional `ref`
  / `copy` / `readonly ref` before the type, followed by the extent
  clause. A `copy` return is only valid on an imported declaration.
- Add the `grow` / `shrink` statements: `grow xs by <value>` and
  `grow xs by n elements filled with v`, plus the rectangular forms
  `grow dimension d of m by <value>` /
  `grow dimension d of m by k elements filled with v`, and
  `shrink xs by n` / `shrink dimension d of m by k`, with `by`,
  `elements`, `filled`, and `dimension` contextual. There is no
  explicit-count form (`grow xs by n = value`): in the value form the
  value _is_ the count.
  Do **not** add `may fail` in 1.0.0 (deferred, Annex B); if the grammar
  accepts it early, semantic analysis must reject it with a clear message.
- Replace `#size of` with a runtime `size of` operator, and remove
  `#count of` (§4.2.14).
- The rank token is recognised **only inside** `array_type`: there is
  no separate lexer pass, so outside a type position `2D` still reads
  as `2` followed by `D`.
- The nested spelling `array of array of …` parses and is accepted for
  jagged arrays; rectangular arrays use the rank-prefixed form (§2.1.7,
  §2.1.12).

#### 4.2.12 Semantic analysis --- distinguish rectangular and jagged arrays

Do not reject an array whose element type is itself an owning array.
`array of array of T` is the explicit jagged representation;
`2D array of T` is the contiguous rectangular representation. Semantic
analysis must preserve the distinction and reject mismatched initialiser
shapes for rank-prefixed rectangular arrays. The separate restrictions
on arrays whose element type is a reference or view (§2.1.12) remain
unchanged; there are no parameter pass modes to reject (LDP-0012). Semantic
analysis must permit dimension-specific resizing of rectangular arrays
and ensure that the rank in a descriptor agrees with the static type.
It must also implement the array-aware vector/matrix operator contracts
in §3.7: validate operand rank, static shape constraints, element types,
and units; emit runtime extent checks where dimensions are dynamic; and
reject incompatible shapes before payload access or result commitment.
A zero extent makes the total element count zero without product
overflow, but it does not waive an operation's shape constraints. A
zero-count fill does not evaluate its element expression; rectangular
resizes that create no slots skip initializer evaluation and shape
checking, while a zero-to-non-empty resizing has no built-in default and
requires the newly added slice to be supplied by an explicit initialiser
(§2.1.8). The form
`ref of view of T` is a semantic error (a view is already non-owning;
references to views are rejected), and `xs as ref of ref of T` is
rejected too. `copy xs as view of T` is a semantic error because a plain
by-value view already copies the descriptor; a `copy` annotation adds
nothing to a `view` or to a `ref of T` parameter either. The diagnostic
points to `readonly view` for the no-write form and to the deferred
materialisation spelling for an owned copy **of a view**.

Passing a `ref of T` value to an owning `array of T` parameter is
likewise a semantic error --- a reference is not implicitly converted to
an owning array (§3.1.4) --- and the diagnostic names both fixes:

```text
ERROR: type mismatch in argument 1 of `sum`
  `s.values` has type `ref of array of i32` (a non-owning reference, §3.1.4)
  parameter `xs` has type `array of i32` (an owning array)
  A reference is not implicitly converted to an owning array (no implicit conversions, §3.6).
  To pass an owned copy at the call site:  sum(copy of s.values)           — O(n) copy
  To pass without copying (needs the definition):  fn sum(xs as ref of array of i32)
  and at the call site:  sum(ref to xs) or sum(s.values)
```

#### 4.2.13 `ARCHITECTURE.md §5.10` --- the array initialiser's value grammar

The uniform fill is a **declaration clause**, not an expression:
`var xs as array of i32 of 10 elements filled with 0` (§2.1.2). The
bracketed forms `[fill N elements with v]` and `[fill with v]` are
removed, and a fill cannot appear in expression position at all. A fill
states its count in the extent clause (§2.1.11), because a single uniform
value says nothing about how many; a statically zero extent is a compile
error, and a count that is zero only at run time does not evaluate the
value (§2.1.2). `[]` is the explicit empty-array literal, and `[0]` is a
one-element zero array.
This is **value** syntax, not a type change.

#### 4.2.14 Diagnostics and operators --- element count and shape

- Diagnostics report the total as `elements`:
  `array index out of bounds (index=6, elements=5)` (§2.1.4), replacing
  `size` in compile-time messages and `length` in runtime ones.
- `#count of` is **removed**. Array source code uses `.elements` for the
  total element count and `.dimensions` for a rank-1 array containing
  the per-dimension counts. `count` remains the rank-1 descriptor's ABI
  field name; rectangular descriptor fields remain `count_i`.
- `#size of` becomes the runtime `size of` returning `u64 in <bytes>`
  (§2.1.13). It is not a compile-time-only intrinsic; it may be folded
  to a constant when the value is known.
- `#type of` and `#unit of` are unchanged.
- **This is a semantic change, not only a rename.** `size of` now
  reports the shallow **content** size --- `.elements × sizeof(T)` for
  an array or an array view, `.bytes` for `text` (or a text view, the
  encoded byte length) and for `binary` (or a binary view) --- not the
  descriptor. Existing `#size of`
  tests that expect the descriptor size, or that assume a compile-time
  constant for a dynamic array, must be updated; `#count of` tests must
  migrate to `.elements` / `.dimensions` (`t.chars` / `t.bytes` for
  `text`, `b.bytes` for `binary`). `size of` carries `<bytes>`;
  `.elements` and the extent values in `.dimensions` carry `<elements>`.

#### 4.2.15 Migration sequencing --- the removals land with the implementation

The bracketed spellings (`i32[5]`, `[i32]`) are **not** removed at
sign-off. They are removed **with the array implementation**, in the
same change that lands the new spelling. The reason: the bracketed forms
are the only array spellings that work today, and §2.1.1 abolishes the
fixed-size array --- so removing them first would leave the test suite
and `examples/complex.lale` without array coverage rather than migrating
them. Sign-off freezes the **design**; the code migration is a separate,
subsequent change. Its scope is the grammar (array type and extent
clause), the AST --- the **Abstract Syntax Tree**, the compiler's
tree-shaped internal copy of the program --- (`array_element`, rank),
the **symbol table** (the compiler's record of names --- variables,
functions, types --- and their properties) and type representation, the
IR type and serialisation, the interpreter's memory manager, the ABI
specification, the type predicates that test for `[`, the diagnostic
vocabulary, and the tests / examples that use the bracketed forms.
The predecessor's phase notes are the historic record.

#### 4.2.16 `builtins.lale` / IR --- read-only descriptor fields

The descriptor fields of `text`, `binary`, and the dynamic array are
**read-only** from Lale code (§3.1.4, §6.1.1). The `text` / `binary`
definitions in `builtins.lale` and the array descriptor description stand;
semantic analysis must reject assignment to these fields (`s.ptr = p`,
`xs.elements = n`). `private` is not sufficient, because FFI code must read
the address.

`IR_SPECIFICATION.md §1` spells the `text` struct as:

```text
%text = type { ptr: ptr, bytes: u64, chars: u64 }
```

The family field name is now `ptr` (§8.1.2), so this example already
matches. The dynamic array's IR spelling is settled as `array<i32>`
(§4.2.6, §8.1.3). For **rank 1**, its descriptor fields are `ptr`, `rank`,
`count`, and `capacity` at the ABI offsets; a rectangular descriptor
instead carries `ptr`, `rank`, and the `count_i` extents with no
capacity. The source-level `.elements` property maps to `count` (rank 1)
or the product of the `count_i` values (rectangular). The layout (offsets
and sizes) does not change.

## 5. Alternatives considered

This section records design ideas that were considered and rejected, with
the reason, so a decision is not revisited without new information.

### 5.1 Jagged multidimensional arrays --- the original proposal's model (replaced)

**Considered.** The original proposal (a jagged array-of-arrays model, since superseded and removed)
modelled `2D array of T` as a **dynamic array of dynamic arrays**: the
outer array held one descriptor per row, each row was a separately
allocated buffer, and rows could have different lengths (a _jagged_
shape). The nested spelling `array of array of T` was **forbidden** as
redundant with the rank prefix, and a contiguous, fixed-size matrix was
deferred to a separate concern (the `inline` field and the specialised
`vec` / `mat` types).

**Replaced.** The contiguous model is adopted instead:

- **One allocation, not one per row.** A contiguous block is a single
  buffer; the jagged model allocates the outer buffer _plus_ one buffer
  per row, and frees them all recursively.
- **Cache locality.** A contiguous row-major block is cache-friendly;
  chasing a row pointer per row is not.
- **C interoperability.** A contiguous row-major block maps directly to a
  C `T[n][m]` array, which the `inline` field and the FFI boundary need;
  a jagged structure must be marshalled by hand.
- **A shape guarantee.** A contiguous block is rectangular by
  construction, which is what matrix/vector arithmetic (§3.7) requires; a
  jagged structure must be checked for equal row lengths at every use.

The nested spelling is therefore **allowed** rather than forbidden, with a
distinct meaning: `2D array of T` is the contiguous rectangular form, and
`array of array of T` is the explicit jagged form for genuinely irregular
data. Making the storage model visible in the type is the point --- the
two spellings are not synonyms.

**Decision.** `2D array of T` is a contiguous rectangular block; nested
`array of array of T` is the jagged form, used only when rows genuinely
differ in length.

### 5.2 Per-dimension capacity in the rectangular descriptor (rejected)

**Considered.** A `{ count_i, capacity_i }` pair for each dimension of a
rectangular descriptor, keeping the live elements in a compact row-major
layout for C interoperability, so that growing a dimension within its
capacity would avoid a reallocation.

**Rejected.** The compact C-compatible layout is precisely what keeps the
capacity from paying for itself:

- Growing the **first** dimension (rows) appends and would benefit, but
  growing any **other** dimension changes the row-major stride, so the
  live elements must be reshuffled in place --- an `O(n)` element move on
  every resize, spare capacity or not.
- That reshuffle is a **strided** move and cache-hostile, often slower
  than a single contiguous `memcpy` into a fresh buffer. For element types
  that own a buffer (`text`, `binary`, nested arrays) it is worse: a
  per-element, ownership-aware relocation, not a byte copy.
- The capacity saves only the allocator call (malloc/free and page
  faults), not the `O(n)` element movement, which happens either way for a
  non-last dimension.
- Allocating a compact destination and moving surviving elements is simpler ---
  no capacity field, no in-place reshape algorithm to write and test ---
  and is frequently no slower, often faster, than the strided reshuffle.

**Decision.** Rectangular arrays are dense and fixed-shape per value: the
descriptor stores only the per-dimension counts, with **no capacity**, and
every shape-changing `grow` / `shrink` creates a compact destination
buffer when the new element count is nonzero, moves surviving elements,
and destructs elements dropped by the new shape. A zero-product shape
has no payload buffer. Rank-1 `array of T` keeps its
`{ ptr, rank, count, capacity }` descriptor and the standard amortised-append
behaviour, which is a separate, well-understood case.

### 5.3 Retain specialised vector and matrix types (rejected)

**Considered.** Keep Lale's built-in specialised vector and matrix types
(`vec2`, `vec3`, `vec4`, and matrix types) alongside the general array
family.

**Rejected.** That keeps two parallel storage and type models in the
language, each needing its own ownership, descriptor, operator, and FFI
rules kept consistent, and every generic operation must then decide which
representation it accepts. The general array family already carries the
rank and shape information those operations need (§3.7), so the
specialised types add a second model without adding capability. Their
supported operations are migrated to array operands instead (§4.2.8).

## 6. Consequences

### 6.1 Performance

#### 6.1.1 The array descriptor

Every array is represented as an **array descriptor** --- a small descriptor
that travels with the value and records its address, rank, and shape. A
`rank` field is stored on **every** rank, so `x.rank` is a read-only,
runtime-readable field for all arrays:

```text
array of T    = { ptr: pointer, rank: u64, count: u64 in <elements>, capacity: u64 in <elements> }
2D array of T = { ptr: pointer, rank: u64, count_1: u64, count_2: u64 }
rD array of T = { ptr: pointer, rank: u64, count_1: u64, ..., count_r: u64 }
```

`ptr` addresses the element buffer; `rank` is the constant rank --- 1 for
`array of T`, 2 for `2D array of T`, and so on. `count` is the rank-1
descriptor's stored element count; `count_i` are the stored counts for
the rectangular dimensions. At source level, `.elements` is the total
element-count property and `.dimensions` returns the per-dimension counts
as an independent rank-1 array value. When only `.dimensions[i]` is used,
the compiler may read the corresponding descriptor count directly without
materialising that temporary array. When `.dimensions` is used as a whole
value (for example `var d = m.dimensions`), the returned temporary has a
compile-time-constant count (`xs.rank` elements) and may be stack-lowered
by §6.1.3 when its data pointer does not escape the frame. `capacity`
appears only on the rank-1
descriptor: it is the allocated element count, and `x.capacity` is a
compile error for a rank greater than one. A rank-1 descriptor is
32 bytes (four 8-byte fields); a rectangular descriptor is `2 + r`
8-byte fields. An owning rank-1 array with `capacity == 0` has a **null** `ptr`
and owns no buffer; any owned rank-1 allocation has `capacity >= 1` (§2.1.3).

The rank field is constant for a given array type and must agree with
that type; it is stored in the descriptor for runtime inspection and ABI
validation, not to make rank dynamically changeable. The descriptor size
therefore depends on rank, while rank itself never changes. The logical
`.elements` property is the product of all dimension counts; indexing the
`.dimensions` property returns the corresponding per-dimension count. There is **no capacity** for a rectangular
array: the allocation holds exactly the product of the counts in compact
row-major order, so `ptr` is always a dense C-style block. Resizing any
dimension replaces the payload buffer when the resulting shape is
non-empty, moves surviving elements to their corresponding indices,
destructs removed elements, and initializes newly created slots (§2.1.8);
no in-place rearrangement is ever required. A zero-product shape has a
null `ptr` and no payload buffer. Ownership remains out-of-band
metadata carried alongside the value, as in the existing proposal (§3.1.2).

The source-level descriptor properties are **read-only** (§3.1.4): `ptr`,
`rank`, `.elements`, `.dimensions`, and (rank 1) `.capacity`. `.elements`
and `.dimensions` are semantic properties; neither requires a dedicated
field beyond the stored counts shown above. The address
field is `ptr` for `text`, `binary`, and every array descriptor (`array.ptr`).

An `array of T` **owns** its buffer, and the compiler manages that
memory automatically: it is freed at scope exit, exactly as for `text`
and `binary` (`ARCHITECTURE.md §5.14b`). An array with `capacity == 0`
owns no buffer, so there is nothing to free. The user never writes
`release` for an array. This widens a deliberately narrow exception ---
the compiler-managed heap types --- from `text` and `binary` to arrays
as well (§3.6).

#### 6.1.2 By default, arrays live on the heap

The straightforward implementation puts every array's buffer on the
heap: one allocation and one free per array, and the elements sit in a
separate block from the surrounding locals. A register-held `pointer`
still makes ordinary indexing a single load through a register base (not
a pointer chase), but the costs differ by access path --- plain
indexing, reference parameters, and inline-field access each have their
own profile, and should be measured separately rather than assumed.

#### 6.1.3 Optimisation: the "count never changes" lowering

A **lowering** is a compiler transformation that rewrites a program into
a cheaper or more concrete form. The one described here keeps an array's
elements in a fixed stack slot instead of heap memory.

Lale already tracks, per variable, whether it is reassigned or shared
(`is_reassigned` / `is_shared`, `ARCHITECTURE.md §4.5.7a`; the columns
are declared in §4.5.8). Adding a "count is provably constant" fact lets
the compiler **keep the descriptor but place the buffer on the stack
instead of the heap**: `var a as array of i32 = [1, 2, 3, 4, 5]` becomes
a fixed-size slot in the **frame** (the per-call area of stack memory)
plus `{ ptr = address of that slot, rank = 1, count = 5, capacity = 5 }`.

A local is **never** moved into a global by this lowering: that would
share one buffer across calls and break recursion and reentrancy. A
module-level array's buffer already lives in static storage (§2.1.6);
static storage is for globals, stack storage for locals.

This is **best-effort, an optimisation and never a semantic promise**: a
constant count is no guarantee of stack storage. It reuses the existing
`is_reassigned` / `is_shared` tracking and silently de-optimises when a
`grow`, a reassignment, or a runtime-count initialiser appears.

**The lowering is restricted.** It is applied only when the compiler can
establish that the array's data pointer does **not** escape the frame.
The escape routes are: passing `.ptr` to an FFI call, exposing the array
through an `inline` field, deriving a raw pointer from the array,
returning the array (which materialises a heap copy anyway), and storing
a reference or view beyond the frame (already a compile error, §3.1.4 /
§3.5.5). If any of these is present --- or the compiler cannot decide ---
the buffer stays on the heap. Because the lowering is best-effort,
restricting it cannot change a program's meaning; it only means that
fewer arrays receive the optimisation. This settles the former "no
escape analysis" assumption --- the earlier idea that the compiler would
not need to check whether a data pointer can outlive its storage: the
optimisation now relies on a **narrow** escape check, not on the absence
of one.

A buffer lowered into **stack storage** is not heap memory and must
never be freed by the heap deallocator; the stack slot is reclaimed when
the frame returns. An array that may grow --- one whose count is not
provably constant --- is kept on the heap from the outset (§6.1.3), so a
stack-lowered array never needs a larger buffer and there is no runtime
transition to the heap. The only way its value outlives the frame is the
return rule, which materialises a heap copy (§3.1.2).

#### 6.1.4 Genuinely dynamic arrays, and the cost of copying

Arrays that really do grow and shrink heap-allocate as a matter of
course --- normal for a resizable array. Deep-copy value semantics can
be expensive for large arrays: passing a million-element array by value
costs `O(n)`. The definition-site warning helps, but it is not a
substitute for an efficient **read-only** pass. That pass is the
`readonly ref of T` reference type of §3.1.4 (and the matching parameter
declaration in LDP-0012), which is **Lale 1.0.0**; what remains deferred
to 2.0.0 is only the _compiler-inferred_ read-only-ness that needs no
declaration (§6.2, `ARCHITECTURE.md §5.14d`). Automatic
allocation and freeing remove the bookkeeping, not the cost, so
allocation-heavy workloads should be benchmarked rather than assumed
cheap. Rectangular resizing is the same shape: it reallocates and moves
the whole compact block (§2.1.7), so a dimension grow or shrink is
`O(total elements)` and repeated one-dimension growth is quadratic.

### 6.2 Version plan

| Feature                                                                                   | Planned for                           | Notes                                                                                                                            |
| ----------------------------------------------------------------------------------------- | ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| Dynamic array type `array of T` (runtime count)                                           | Lale 1.0.0                            | one array type for every count                                                                                                   |
| Array type notation `array of T`; rank prefix `2D` / `3D`                                 | Lale 1.0.0                            | brackets never spell a type; `[]` is the empty literal (§2.1.9, §2.1.12)                                                         |
| Complete initialisation, bounds checking                                                  | Lale 1.0.0                            | core correctness guarantees                                                                                                      |
| Deep-copy value semantics; `ref` / `copy`                                                 | Lale 1.0.0                            | ownership rules per §3.1.2                                                                                                       |
| Compiler-managed array memory (auto-free)                                                 | Lale 1.0.0                            | as `text` / `binary`                                                                                                             |
| `grow` / `shrink` / `by` resizing                                                         | Lale 1.0.0                            | arrays are dynamic; resizing is intrinsic                                                                                        |
| `inline array of T of n elements` fixed struct fields                                     | Lale 1.0.0                            | C-compatible layout                                                                                                              |
| References (`ref of T`: arrays, `text`, `binary`; `inline` fields, FFI `ref`, `ref to x`) | Lale 1.0.0                            | whole-range, non-owning; the 1.0.0 half of non-owning access                                                                     |
| `readonly` references                                                                     | Lale 1.0.0                            | declared capability modifier (§3.1.4); replaces `const ref`                                                                      |
| `readonly` views                                                                          | Lale 2.0.0                            | the same modifier on `view of T`                                                                                                 |
| FFI ownership `ref` / `copy` / `readonly ref`                                             | Lale 1.0.0                            | C → Lale direction                                                                                                               |
| Array rendering (§3.4)                                                                    | Lale 1.0.0                            | plain `write`, JSON `debug`                                                                                                      |
| View rendering (§3.4)                                                                     | Lale 2.0.0                            | the same rules applied to a view                                                                                                 |
| "Count never changes" stack lowering (best-effort)                                        | Lale 1.0.0 (best-effort; implemented) | optimisation only; never a semantic promise; not part of the 1.0.0 language contract                                             |
| Ranged **views** (`view of T`, `xs[a to b]`)                                              | Lale 2.0.0                            | sub-range windows; the deferred part of non-owning access                                                                        |
| Freeze rule for references                                                                | Lale 1.0.0                            | `grow` / `shrink` / reassignment of an array; reassignment of `text` / `binary`                                                  |
| Freeze rule for ranged views                                                              | Lale 2.0.0                            | `shrink` / reassignment only; a view survives growth                                                                             |
| Recoverable allocation failure (`may fail`)                                               | later version                         | 1.0.0 is abort-only on failure; adding it later is additive                                                                      |
| `inline array of T of len elements` (flexible field)                                      | later version                         | needs variable-sized-struct semantics                                                                                            |
| `view of view of T`                                                                       | later version                         | additive, non-breaking                                                                                                           |
| Compiler-inferred read-only references (`ARCHITECTURE.md §5.14d`)                         | Lale 2.0.0                            | inference, not declaration                                                                                                       |
| Escaping references via provenance / lifetime analysis                                    | later version                         | additive relaxation of the 1.0.0 "references never escape" rule (§3.1.4, §8.1.2)                                                 |
| Zero-copy + own at the FFI boundary                                                       | Lale 2.0.0                            | `unsafe`, additive                                                                                                               |
| `usize` / `isize` (pointer-sized integers)                                                | Lale 2.0.0                            | 1.0.0 FFI uses `u64`/`i64` (roadmap §1)                                                                                          |
| Rectangular multidimensional arrays                                                       | Lale 1.0.0                            | contiguous row-major live block; per-dimension counts, no spare capacity; reshape moves survivors and destructs dropped elements |
| Jagged nested arrays (`array of array of T`)                                              | Lale 1.0.0                            | explicit nested form; rows may differ in size                                                                                    |
| Replacing specialised vector and matrix data types with arrays                            | Lale 1.0.0                            | migrate supported operations to shape-checked array operators; audit literals, ABI, and existing programs                        |
| Generics                                                                                  | separate concern                      | needed for "any element type", independent of this design                                                                        |

The layering is deliberate: 1.0.0 ships **owned arrays plus a narrow
whole-range reference**, and defers **ranged views**, **recoverable
allocation failure**, and **advanced systems interop** (flexible fields,
foreign-buffer adoption, extra ABI mappings) --- so 1.0.0 does not
depend on range invalidation, global view tracking, liveness, failure
recovery, and variable-sized-struct layout all at once.

## 7. Acceptance criteria

**Scope:** zero-extent semantics (§2.1.7), zero-extent resizing and
evaluation order (§2.1.8), zero-operand mathematics (§3.7), and
pivot-selection determinism for `determinant` / `inverse` (§3.7).

**Purpose:** these are the corners where the interpreter and a future
AOT backend can diverge in user-visible ways first — not because the
arithmetic is hard, but because the _discrete_ decisions (is a shape
valid, is an initializer evaluated, is a matrix singular, which row wins
a tie) are exactly the ones two independent implementations guess
differently. Most tests assert a discrete, checkable fact (a shape, a count, a
classification, whether an initializer was evaluated). The P1
`determinant` / `inverse` group additionally asserts bit-exact
floating-point results (Tier C), because §3.7 makes the elimination
bit-deterministic.

---

### 7.1 How to run the matrix

#### 7.1.1 Three-tier pass criteria

| Tier              | Criterion                                                                                                                                                           | Applies to                                                               |
| ----------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| **A — exact**     | Integer values, shapes, `.dimensions`, `.elements`, `.rank`, singular/not-singular classification, abort-vs-success, compile-error-vs-accept, diagnostic substrings | must be **identical** across backends                                    |
| **B — tolerance** | Floating-point results, compared with relative tolerance `1e-12` for the fixtures here (all are small, well-conditioned unless stated)                              | must agree within tolerance; low-order bits need not match               |
| **C — bit-exact** | `determinant` / `inverse` results, including the zero/non-zero singularity classification                                                                           | must be **bit-for-bit identical** across backends (§3.7 bit-determinism) |

NaN comparison is its own rule: two NaN results "agree" (both NaN, per
IEEE 754 `isNaN`), never via `==`. Tier C replaces Tier B for
`determinant` / `inverse`: because the elimination is bit-deterministic
(§3.7), those results --- including the zero/non-zero classification ---
must match bit-for-bit, not merely within tolerance. Tier C compares
**non-NaN** values bit-for-bit; NaNs use the `isNaN` rule above (payload
ignored).

#### 7.1.2 Harness requirements

1. **Abort tests run in their own process.** Any test whose expected
   outcome is a fatal failure must run alone; the harness asserts
   (a) abnormal termination, (b) the diagnostic substring. The spec
   promises the target is "unchanged up to the abort" — that is
   white-box; the black-box test is the clean message.
2. **Diagnostic matching is substring, not full text.** Line/column
   numbers differ between backends. Assert the invariant fragments, e.g.
   `index=[2, 5]`, `dimensions=[3, 4]`, `elements=5`, and the fix-naming
   lines of §4.2.12 / §3.7.
3. **Compile-error tests assert rejection and the named fix.** E.g. the
   jagged-operand diagnostic must contain both `array of array of i32`
   and `2D array of i32`.
4. **Dual-backend protocol.** The same fixture directory runs on the
   interpreter today and on the AOT backend later; a driver script
   records `{tier, result, exit, message-substrings}` per test and diffs
   Tier A exactly, Tier B within tolerance, and Tier C bit-for-bit.
5. **Side-effect observation.** Several tests need to prove an
   initializer was _not_ evaluated. Use a module-level counter
   incremented by a helper function:

```lale
var eval_count as i32 = 0

fn counted_zero() returns i32
    eval_count = eval_count + 1
    return 0
end fn

fn counted_2x2() returns 2D array of i32
    eval_count = eval_count + 1
    return [[9, 9], [8, 8]]
end fn

fn try_read(n as u64) returns array of i32?
    eval_count = eval_count + 1
    if n == 1
        return nothing
    end if
    var xs as array of i32 of n elements filled with 0
    return xs
end fn
```

`eval_count` is read after the operation; the expected count is part of
each test. Reset `eval_count` to zero before each test that uses it, so an
expected count does not depend on which tests ran earlier. With the value
form there is no count to mismatch, so the old count-mismatch fixture is
gone; a rectangular shape mismatch is covered by Z3.05.

---

### 7.2 Group Z1 — Rank-1 zero semantics

Shared fixtures (reset before each test): `var e as array of i32 = []`; `var a as array of i32 = [1, 2, 3]`; `var one as array of i32 = [0]`.

| ID     | Action                                                                                                        | Expected                                                                                                                                                                                | Tier |
| ------ | ------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| Z1.01  | read `.elements`, `.capacity`, `.rank`, `.dimensions` of the shared `e` (=[ ])                                | `0`, `0`, `1`, `[0]` (a one-element array containing zero — **not** `[]`)                                                                                                               | A    |
| Z1.02  | `debug e` vs `debug one` (the shared fixtures; an array literal has no element type of its own)               | `{"dimensions": [0], "values": []}` vs `{"dimensions": [1], "values": [0]}`                                                                                                             | A    |
| Z1.03  | `var z as array of i32 of n elements filled with counted_zero()` with `n == 0` at run time; read `eval_count` | `z.elements == 0`; **`eval_count == 0`** — a run-time zero count never evaluates the fill value                                                                                         | A    |
| Z1.03b | `var z as array of i32 of 0 elements filled with counted_zero()`                                              | compile error: a statically zero extent leaves nothing to fill (§2.1.2)                                                                                                                 | A    |
| Z1.04  | `grow e by (n as u64) elements filled with counted_zero()` with `n == 0`; read `eval_count`                   | no-op: `e.elements == 0`; `eval_count == 0` (a run-time zero count does not evaluate the value)                                                                                         | A    |
| Z1.05  | `shrink e by 0` on an empty array                                                                             | no-op, no failure                                                                                                                                                                       | A    |
| Z1.06  | using the shared `a` (=[1, 2, 3]): `grow a by [4, 5]`; `shrink a by 5`                                        | `a.elements == 0`; after the grow `a.capacity >= 5`, and `shrink` preserves that capacity unchanged — `a` may have a non-null `ptr`; **no valid element access exists** (`a[1]` aborts) | A    |
| Z1.07  | `shrink a by 4` when `a.elements == 3`                                                                        | abort; message names the shrink and the count (substrings `cannot shrink by 4` and `3 elements`)                                                                                        | A    |
| Z1.08  | `loop var i as u64 from 1 to e.elements` over an empty array                                                  | zero iterations, no bounds failure                                                                                                                                                      | A    |
| Z1.09  | `e == e` ; `one == e` ; `one == one`                                                                          | true; false; true (counts compared first)                                                                                                                                               | A    |
| Z1.10  | reset `a` to `[7]`, then `grow a by [counted_zero(), counted_zero()]`                                         | one evaluation **per listed element** — for a literal list the values are already evaluated, so `eval_count == 2` and result is `[7, 0, 0]`                                             | A    |

---

### 7.3 Group Z2 — Rectangular zero-extent declarations (§2.1.7)

Fixtures:

```lale
var no_columns as 2D array of i32 of 3 by 0 elements
var no_rows    as 2D array of i32 of 0 by 5 elements
var no_both    as 2D array of i32 of 0 by 0 elements
```

| ID    | Action                                                            | Expected                                                                                                                            | Tier |
| ----- | ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ---- |
| Z2.01 | `no_columns.elements`, `no_columns.dimensions`, `no_columns.rank` | `0`; `[3, 0]`; `2` — **shape survives** although the payload is empty                                                               | A    |
| Z2.02 | `no_columns[1]` — selecting one index of a 3×0 matrix             | valid: a rank-1 value with `.elements == 0`, `.dimensions == [0]`                                                                   | A    |
| Z2.03 | `no_columns[1][1]`                                                | abort: a full index of a 3×0 matrix lists the whole shape — `index=[1, 1], dimensions=[3, 0]`                                       | A    |
| Z2.04 | `no_rows[1]`                                                      | abort: `index=[1], dimensions=[0, 5]` — the matrix has no first row                                                                 | A    |
| Z2.05 | `no_both.dimensions`, `no_both.elements`                          | `[0, 0]`; `0`                                                                                                                       | A    |
| Z2.06 | `debug no_columns`                                                | `{"type": "i32", "unit": "", "dimensions": [3, 0], "values": []}` — dimensions distinguish it from `0 by 5`                         | A    |
| Z2.07 | `2D array of i32 of 5 elements` (rank 2, one extent)              | compile error                                                                                                                       | A    |
| Z2.08 | `array of i32 of 5 by 3 elements` (rank 1, two extents)           | compile error                                                                                                                       | A    |
| Z2.09 | `2D array of i32 of 0 by 5 elements` at module scope              | accepted; static data, null `ptr`, no runtime allocation at module load                                                             | A    |
| Z2.10 | `var m as 2D array of i32 = [[1, 2], [3]]`                        | compile error: rows must share a shape (statically known here)                                                                      | A    |
| Z2.11 | `var m as 2D array of i32 = [[], [], []]`                         | accepted: an empty row literal `[]` matches a zero column extent, so this is a `3 × 0` matrix with `.dimensions == [3, 0]` (§2.1.7) | A    |

---

### 7.4 Group Z3 — Zero-extent resizing and evaluation order (§2.1.8)

Fixtures:

```lale
var m30 as 2D array of i32 of 3 by 0 elements
var m05 as 2D array of i32 of 0 by 5 elements
var m22 as 2D array of i32 = [[1, 2], [3, 4]]
var m22_text as 2D array of text = [["a", "b"], ["c", "d"]]
var xs as array of i32 = [7]                // Z3.14 (reset per test)
```

**Zero-slot growth (shape-only).** The central rule: when the added
slice contains zero element slots because _another_ extent is zero, the
initializer is neither evaluated nor shape-checked.

| ID    | Action                                                                                    | Expected                                                                                                                                                                                                    | Tier |
| ----- | ----------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| Z3.01 | `grow dimension 1 of m30 by 2 elements filled with counted_zero()`                        | shape becomes `[5, 0]`; `.elements == 0`; **`eval_count == 0`** — the added rows have zero columns, so the value is skipped entirely                                                                        | A    |
| Z3.02 | `grow dimension 2 of m05 by 2 elements filled with counted_zero()`                        | shape becomes `[0, 7]`; `eval_count == 0` (added block is 0×2 → zero slots)                                                                                                                                 | A    |
| Z3.03 | `grow dimension 1 of m22 by (n as u64) elements filled with counted_zero()` with `n == 0` | no-op: shape stays `[2, 2]`; `eval_count == 0` (a run-time zero count short-circuits)                                                                                                                       | A    |
| Z3.04 | `grow dimension 2 of m30 by [[1, 2], [3, 4], [5, 6]]`                                     | the added block is 3×2 (**nonzero slots**) — the value is shape-checked and its elements moved in; result `[[1, 2], [3, 4], [5, 6]]` (m30 was 3×0 → result 3×2)                                             | A    |
| Z3.05 | Same as Z3.04 but the value is shaped 2×2 (`[[1, 2], [3, 4]]`) — dimension 1 is 2, not 3  | shape mismatch — a compile-time error when statically provable (as here), otherwise a runtime failure; abort before any modification                                                                        | A    |
| Z3.06 | `grow dimension 1 of m22 by [7, 8]` (singleton-slice omission)                            | result `[[1, 2], [3, 4], [7, 8]]` — the value is a single rank-1 slice of `.dimensions[2]` elements                                                                                                         | A    |
| Z3.07 | `grow dimension 2 of m22 by [7, 8]`                                                       | result `[[1, 2, 7], [3, 4, 8]]` — growing columns appends a column (2×2 → 2×3), not replaces one                                                                                                            | A    |
| Z3.08 | `grow dimension 1 of m22 by [[9, 9], [8, 8]]`                                             | result `[[1,2],[3,4],[9,9],[8,8]]` — a rank-2 `2×2` value adds two rows                                                                                                                                     | A    |
| Z3.09 | `shrink dimension 2 of m22_text by 2`                                                     | shape `[2, 0]`; `.elements == 0`; payload released (ptr null); all four removed `text` elements destructed exactly once (white-box, leak detector)                                                          | WB   |
| Z3.10 | `shrink dimension 2 of m05 by 3`                                                          | shape `[0, 2]` — amount checked against the **selected dimension's extent (5)**, not the total `.elements (0)`; succeeds                                                                                    | A    |
| Z3.11 | `shrink dimension 1 of m22 by 3`                                                          | abort: 3 > extent 2; message names the dimension and extent                                                                                                                                                 | A    |
| Z3.12 | `shrink dimension 1 of m30 by 0`                                                          | no-op                                                                                                                                                                                                       | A    |
| Z3.13 | `grow dimension 2 of m22 by [9, 9]`; `shrink dimension 2 of m22 by 1`                     | values return to `[[1, 2], [3, 4]]` exactly (verifies the _result_; `i32` cannot distinguish move from copy — proving move semantics needs a resource-owning type under a white-box allocator, as in Z3.09) | A    |

**Conditional growth (Annex B):**

| ID    | Action                                                                                                                                       | Expected                                                                                                                                                                              | Tier |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| Z3.14 | `grow xs by try_read(1)` (`try_read(1)` returns `nothing`)                                                                                   | grow **skipped**, no failure, `xs` unchanged; **`eval_count == 1`** — the value was evaluated once and returned `nothing`                                                             | A    |
| Z3.16 | Atomicity: `eval_count` after a **successful** `grow dimension 2 of m22 by counted_2x2()`                                                    | the value is evaluated **exactly once** (`eval_count == 1`)                                                                                                                           | A    |
| Z3.17 | Partial-copy cleanup (white-box): deep-copy a nested `array of array of i32` under an artificial allocation cap                              | already-allocated copy buffers are released before the abort; no double-free (leak detector / ASAN run)                                                                               | WB   |
| Z3.18 | Survivor-move (white-box): grow a `2×2` matrix of dynamically-constructed `text` (each owning heap bytes) by one column, then shrink it back | surviving `text` payloads keep their identity (same backing bytes, not re-derived or double-freed); removed elements destructed exactly once (instrumented allocator / leak detector) | WB   |

Tier **WB** = white-box: run under the interpreter's leak detector or an
instrumented allocator; these cannot be asserted from Lale source.

---

### 7.5 Group Z4 — Zero-check-before-product and overflow guards (§2.1.3, §2.1.7)

| ID    | Action                                                                              | Expected                                                                                                                                                                                                                    | Tier |
| ----- | ----------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| Z4.01 | `var m as 2D array of i64 of 0 by 9223372036854775807 elements`                     | **accepted**: the zero extent is seen before the product is multiplied; no overflow failure, no allocation. `.elements == 0`, `ptr` null                                                                                    | A    |
| Z4.02 | `var m as 2D array of i64 of 4294967296 by 4294967296 elements`                     | **clean failure**: every extent is nonzero, so the product is computed — it overflows `u64` — and the overflow check fires _before_ any allocation attempt. Must abort with a message, never hang or attempt the allocation | A    |
| Z4.03 | Byte-size overflow: `var m as 2D array of i64 of 2000000000 by 2000000000 elements` | element product fits `u64` but `× 8` bytes overflows → clean failure before allocation                                                                                                                                      | A    |
| Z4.04 | `var m as 3D array of i64 of 4294967296 by 4294967296 by 0 elements`                | accepted: the later zero extent is seen before the earlier nonzero extents' product (which would overflow `u64`) is multiplied; `.elements == 0`, `ptr` null, no allocation                                                 | A    |

---

### 7.6 Group M1 — Mathematics with zero-extent operands (§3.7)

Fixtures:

```lale
var a20 as 2D array of f64 of 2 by 0 elements in <m>   // 2×0, metres
var a03 as 2D array of f64 of 0 by 3 elements in <s>   // 0×3, seconds
var a30 as 2D array of f64 of 3 by 0 elements in <m>   // 3×0, metres
var a23 as 2D array of f64 of 2 by 3 elements in <m>   // 2×3, metres
var e_m  as array of f64 in <m> = []                  // empty vector, metres
var e_s  as array of f64 in <s> = []                  // empty vector, seconds
var e_t  as array of text = []                        // empty vector, text
var z00  as 2D array of f64 of 0 by 0 elements        // 0×0, dimensionless
```

| ID    | Action                                                                            | Expected                                                                                                                                                                                                               | Tier |
| ----- | --------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| M1.01 | `a20 * a03`                                                                       | `2 × 3` matrix of zeros; `.dimensions == [2, 3]`; each zero carries the **product unit `<m·s>`** (verify with `#unit of` at compile time); the empty-sum convention, not a shape error                                 | A    |
| M1.02 | `a03 * a30` (0×3 times 3×0)                                                       | `0 × 0` result, retaining the shape                                                                                                                                                                                    | A    |
| M1.03 | Shape mismatch **with** a zero: `a20 * a23` (`2×0` times `2×3`)                   | compile-time error (both shapes statically known) — zero is a valid inner extent, **not a wildcard**; the left column extent (0) must equal the right row extent (2)                                                   | A    |
| M1.04 | `e_m dot e_m`                                                                     | `0.0` in `<m²>` (the **product unit**, not the element unit); two empty arrays of equal count are valid dot operands                                                                                                   | A    |
| M1.05 | `e_m dot e_s`                                                                     | `0.0` in `<m·s>` (the **product unit**); two empty arrays with different units are valid dot operands — units multiply, the empty case does not waive unit propagation                                                 | A    |
| M1.06 | `a20 * e_m` (2×0 matrix × length-0 vector)                                        | length-2 vector of zeros in **`<m²>`** (matrix `<m>` × vector `<m>` — element units multiply); inner extent 0 == vector length 0 ✓                                                                                     | A    |
| M1.07 | A `0 × 0` matrix × an empty vector                                                | length-0 vector                                                                                                                                                                                                        | A    |
| M1.08 | `transpose` of a `3 × 0` matrix                                                   | `0 × 3`; `.dimensions == [0, 3]`; a fresh array value with an **empty** payload (null `ptr`, no allocation) — not a newly allocated block (source preserved)                                                           | A    |
| M1.09 | `transpose` of `z00`                                                              | `0 × 0`                                                                                                                                                                                                                | A    |
| M1.10 | `determinant(z00)` (dimensionless)                                                | `1.0` — the empty product                                                                                                                                                                                              | A    |
| M1.11 | `inverse(z00)`                                                                    | the optional result holds the `0 × 0` matrix itself — **not** `nothing`                                                                                                                                                | A    |
| M1.12 | `determinant` of a `0×0` matrix in `<m>` declared with a **static** extent clause | accepted (the extent is a compile-time constant, satisfying the unit rule); result unit is `U⁰` = dimensionless. This exercises the boundary of the deliberate over-rejection, which applies only to _runtime_ extents | A    |
| M1.13 | `e_m cross e_m`                                                                   | rejected — length ≠ 3, and the empty case does not waive it                                                                                                                                                            | A    |
| M1.14 | `e_m dot e_t`                                                                     | rejected — element type mismatch (`f64` vs `text`); the empty case does not waive element-type checking                                                                                                                | A    |

---

### 7.7 Group M2 — Static rejections (§3.7, §4.2.12)

Each asserts a **compile error** whose diagnostic contains the named fix
(Tier A on the substrings):

| ID    | Source                                                                                       | Diagnostic must name                                                               |
| ----- | -------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| M2.01 | `var rows as array of array of i32 = [[1,2],[3]]`; `rows * rows`                             | `array of array of i32` (jagged) vs `2D array of i32`, with the example fix        |
| M2.02 | `v * m` — rank-1 left operand of `*` with a matrix on the right                              | the rejection of `vector * matrix`; suggest `dot`/`cross` or an explicit transpose |
| M2.03 | `v * w` — two rank-1 operands of `*`                                                         | `dot` / `cross`                                                                    |
| M2.04 | `2D array of i32` (integer elements) operand to `determinant` / `inverse`                    | floating-point-only rule; no implicit conversion                                   |
| M2.05 | `2D array of f64 in <K>` parameter with runtime extent, `determinant(m)` inside the function | both fixes: dimensionless elements, or a compile-time-constant extent              |
| M2.06 | Element-wise `+` of a `2×3` and a `3×2` (statically known)                                   | identical-dimensions rule                                                          |
| M2.07 | `xs as ref of view of array of i32` parameter                                                | "a view is already non-owning"; points to `readonly view`                          |

**M2.07 is deferred** with the ranged-view layer: `view of T` is itself rejected
as unimplemented in 1.0.0 (§4.1, §6.2), so the row becomes testable only when
views land.

---

### 7.8 Group P1 — Pivot selection and singularity (§3.7)

**Why this group needs care.** The mathematical results of `determinant`
/ `inverse` are unique, but their _values_ depend on the floating-point
elimination. §3.7 makes that elimination **bit-deterministic** (same
operations, same order, round-to-nearest-even, no fused-multiply-add
contraction unless both backends do it identically, no extended
precision, gradual underflow), so the pivot sequence, the zero/non-zero
classification, and the final results are all bit-identical across
backends. Consequences:

1. Black-box tests assert **classification** exactly (Tier A) and
   **values** bit-for-bit (Tier C).
2. The tie-break ("largest magnitude; on an exact tie the **lowest row
   index** wins; on a NaN the **lowest NaN row** wins") is verified
   white-box via the shared elimination routine.
3. **P1.12 is a test-only verification hook**, not part of the language
   contract: the `--dump-pivots` pivot log records the **full
   elimination trace** (column, pivot row, pivot value, and each
   elimination update), so a test can confirm that both backends produce
   the identical elimination the bit-determinism requirement (§3.7)
   demands. The numerical results and pivot decisions are the contract;
   the trace is the tool used to check them.

| ID    | Fixture                                                                      | Expected                                                                                                                                                                                                                                                                                                                                                  | Tier                               |
| ----- | ---------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- |
| P1.01 | `[[1, 2], [2, 4]]`                                                           | singular: exactly-zero pivot after elimination; `inverse` → `nothing`; `determinant` → exactly `0.0`                                                                                                                                                                                                                                                      | A                                  |
| P1.02 | **Underflow cornerstone:** `diag(1e-308, 1e-308)` in `f64`                   | pivots are `1e-308 ≠ 0` → **invertible**; `inverse` returns the optional matrix `diag(1e308, 1e308)`; `determinant` computes to `0.0` (the product underflows) even though the matrix is _not_ singular. This proves "zero pivot, not zero determinant, is the singularity test"                                                                          | A (classification) / C (bit-exact) |
| P1.03 | Tie: `[[1, 2], [1, -3]]` — column-1 entries tie at magnitude 1               | lowest row index wins (no swap). Result: inverse/det correct bit-for-bit. White-box companion: the shared routine reports pivot row 1                                                                                                                                                                                                                     | C / WB                             |
| P1.04 | Opposite-sign tie: `[[1, 0], [-1, 5]]`                                       | same as P1.03; the tie-break must not compare signed values (magnitude tie, `abs(1) == abs(-1)`)                                                                                                                                                                                                                                                          | C / WB                             |
| P1.05 | 3-cycle permutation matrix `[[0, 1, 0], [0, 0, 1], [1, 0, 0]]`               | column 1 forces a swap to row 3 (entries 0, 0, 1); `determinant` → `1.0` (bit-exact) — the swap-parity sign correction is exercised and both backends must agree on the **number of swaps**, hence the sign                                                                                                                                               | C, sign is A                       |
| P1.06 | NaN: `[[NaN, 1], [1, 1]]`                                                    | **not** classified as singular (NaN is not an "exactly-zero pivot"); results are NaN                                                                                                                                                                                                                                                                      | A (classification) / NaN-agreement |
| P1.07 | Infinity: `[[inf, 1], [1, 1]]`                                               | not singular; result NaN/inf per IEEE 754 propagation; never a spurious `nothing`                                                                                                                                                                                                                                                                         | A (classification)                 |
| P1.08 | **No-tolerance rule:** `[[1, 1], [1, 1 + 1e-15]]`                            | pivots remain nonzero → `inverse` returns a matrix with huge entries, **not** `nothing`. An implementation that adds an epsilon tolerance fails this test                                                                                                                                                                                                 | A (classification)                 |
| P1.09 | Coupling: every P1.01-class fixture                                          | a zero pivot implies singular: `inverse → nothing` and `determinant == 0.0`. A zero determinant does **not** imply singularity — underflow (P1.02) also yields `determinant == 0.0` with no zero pivot. No fixture may show `inverse → nothing` with a nonzero determinant                                                                                | A                                  |
| P1.10 | Unit-static determinant: `3 × 3` matrix in `<K>` with a static extent        | accepted; `#unit of determinant(m)` is `<K³>` — a compile-time check, so it also verifies the unit rule without running anything                                                                                                                                                                                                                          | A                                  |
| P1.11 | 4×4 fixture: `[[1, 2, -1, 0], [-1, 0, 2, -1], [1, 2, 1, 1], [0, -1, -2, 2]]` | deterministic classification; values bit-for-bit; white-box pivot-selection routine selects the identical pivots and swaps                                                                                                                                                                                                                                | C / WB                             |
| P1.12 | Cross-backend pivot-log protocol                                             | for each fixture, the instrumented interpreter flag dumps the full elimination trace — each pivot selection `(column, pivot_row, pivot_value)` and each elimination update `(i, j, new_value)`; where the AOT backend exposes the same log, the harness diffs it bit-for-bit (Tier C). The interpreter half exists: `lale run --dump-pivots` (2026-11-22) | WB                                 |
| P1.13 | Multiple-NaN tie: `[[NaN, 1], [NaN, 1]]` — two NaN in column 1               | the **lowest row index containing NaN** (row 1) is selected; not singular; result NaN; white-box pivot-selection routine selects row 1                                                                                                                                                                                                                    | A / WB                             |
| P1.14 | Infinity inverse: `[[+∞, 0], [0, 1]]`                                        | not singular (pivot `+∞` is not an exactly-zero pivot); `inverse` = `[[0, 0], [0, 1]]` — **finite**, because `1 ÷ +∞ = 0`; never `nothing`                                                                                                                                                                                                                | A (classification) / C (bit-exact) |
| P1.15 | Non-finite + zero pivot: `diag(+∞, 0)` = `[[+∞, 0], [0, 0]]`                 | **singular**: first pivot `+∞` (not zero), second pivot exactly `0`; `inverse → nothing`; `determinant == 0.0` (the singularity rule takes precedence over `+∞ × 0 = NaN`); establishes that a non-finite entry does not prevent singularity (§3.7)                                                                                                       | A                                  |

**White-box hook (test-only, not part of the contract).** Both backends
may expose the full elimination trace that P1.12 compares, but the trace
is a debug/test facility, not a language or implementation obligation. The
interpreter exposes it as `lale run --dump-pivots` (implemented
2026-11-22, hidden from `--help`): one line per pivot selection
(`pivot column=<c> row=<r> value=<v>`) and one per elimination update
(`eliminate row=<i> column=<j> value=<v>`), 1-based, with the shortest
round-trip float spelling, and a singular matrix's exactly-zero pivot
reported before the routine gives up. The bit-determinism contract (§3.7)
is on the numerical results and pivot decisions; the trace is how a test
verifies it.

---

### 7.9 Group F1 — Zero-extent cases at the FFI boundary (§3.3.2, §4.2.5)

Fixtures use small C stubs compiled into the test harness.

| ID    | Stub behaviour                                                                      | Expected                                                                                                                                                                                                                   | Tier |
| ----- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---- |
| F1.01 | Returns `(NULL, 0)`                                                                 | a valid **empty** rank-1 array/reference: `n == 0` is the sanctioned null case; no dereference, no failure                                                                                                                 | A    |
| F1.02 | Returns `(NULL, 5)`                                                                 | runtime contract-violation error ("null pointer with n > 0"), not a segfault through the descriptor                                                                                                                        | A    |
| F1.03 | Rectangular zero-product: stub returns a **non-null** pointer for `0 × 0` / `3 × 0` | Lale must set the descriptor's `ptr` to null and accept the value (`.elements == 0`, dimensions correct); the stray allocation is the foreign side's contract breach — Lale must not crash and must not attempt to free it | A    |
| F1.04 | Rectangular zero-product: stub correctly returns `NULL`                             | accepted, clean                                                                                                                                                                                                            | A    |
| F1.05 | Passing `xs.elements` to a unitless `count as u64` parameter                        | **warning** with the §4.2.5 text: names `xs.elements`' unit `<elements>`, the parameter, and the fix (declare `in <elements>` in the import)                                                                               | A    |
| F1.06 | Import declares `count as u64 in <elements>`; caller passes a `<bytes>` value       | **error** (a declared unit mismatch), not a warning                                                                                                                                                                        | A    |
| F1.07 | A zero-count FFI `ref` (rank 1) followed by releasing via `lib_free(x.ptr)`         | **assert `x.ptr` round-trips the library's pointer** — §2.1.3/§4.2.4 state that an FFI `ref` / `readonly ref` return preserves the returned pointer verbatim, whatever the count                                           | A    |

---

### 7.10 Declaration and fill semantics (§2.1.2)

| ID    | Action                                                                                 | Expected                                                                                                                    | Tier |
| ----- | -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ---- |
| D1.01 | `unsafe decl buffer as array of i32 of 1000 elements`                                  | `.elements == 1000` immediately; the elements are uninitialised and the programmer must fill them before reading (§2.1.2)   | A    |
| D1.02 | `unsafe decl xs as array of text of 10 elements`                                       | compile error: `unsafe decl` requires a **cleanup-free** element type, and `text` needs destruction (§2.1.2, §8.1.2)        | A    |
| D1.03 | `var m as array of array of i32 of 3 elements filled with [1, 2]`; then `m[1][1] = 99` | `m[2][1] == 1` and `m[3][1] == 1` — the fill produced a **deep copy** per element, so the siblings are independent (§2.1.2) | A    |

---

### 7.11 Gaps surfaced while drafting this matrix

All three gaps found while drafting this matrix are now resolved in the
specification:

1. **NaN as a pivot candidate — resolved.** §3.7 now states that if one
   or more entries in the active column are NaN, the lowest row index
   containing NaN is selected as the pivot. P1.13 exercises it.
2. **Zero-count FFI `ref` pointer preservation — resolved.** §2.1.3 /
   §3.5.3 / §4.2.4 state that an FFI `ref` / `readonly ref` return
   preserves the returned pointer verbatim, whatever the count. F1.07
   exercises it.
3. **`[[], [], []]` as a rectangular literal — resolved.** §2.1.7 states
   that an empty row literal `[]` matches a zero column extent, so
   `[[], [], []]` is a `3 × 0` matrix. Z2.11 exercises it.

---

### 7.12 Traceability

| Group | Spec sections exercised                                                                                                 |
| ----- | ----------------------------------------------------------------------------------------------------------------------- |
| Z1    | §2.1.2 (fill/literals), §2.1.3 (capacity invariants), §2.1.8 (no-ops, failures), §3.4 (rendering)                       |
| Z2    | §2.1.7 (zero extents, shape preservation), §2.1.12 (rank/extent agreement), §2.1.4 (bounds diagnostics)                 |
| Z3    | §2.1.8 (evaluation order, zero-slot skips, value shapes, singleton omission), Annex B (causes 2, 4, 5)                  |
| Z4    | §2.1.3, §2.1.7 (zero-before-product, overflow checks), §4.2.4                                                           |
| M1    | §3.7 (empty-sum/empty-product conventions, unit rules, zero-as-valid-extent)                                            |
| M2    | §3.7 (static contracts), §4.2.12 (diagnostics with named fixes)                                                         |
| P1    | §3.7 (zero-pivot singularity, tie-break, underflow, NaN/inf, no tolerance, bit-determinism), §8.1.2 (backend agreement) |
| F1    | §3.3.2 (null rules, text/binary), §4.2.5 (unit warning, zero-product return rule)                                       |
| D1    | §2.1.2 (`unsafe decl` cleanup-free restriction, fill deep-copy independence)                                            |
| R1    | §3.1.4, §3.1.5 (general reference coverage, `value at`, freeze/escape, optional and lexicon targets)                    |

**Priority note.** If time forces a subset, the highest-value rows are:
**Z3.01–Z3.03** (the zero-slot value skip is the rule most likely
to be implemented inconsistently), **Z4.04** (a later zero is found
before the earlier nonzero product overflows), **M1.03**
(zero-is-not-a-wildcard),
**P1.02** (the underflow cornerstone), **P1.08** (the no-tolerance
rule), and **P1.03** (the pivot tie-break). These are
where a silent divergence would corrupt user data or misreport
singularity rather than merely round differently.

### 7.13 Group R1 — General references (§3.1.4, §3.1.5)

| ID    | Action                                                                                                        | Expected                                                                                                                  | Tier |
| ----- | ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ---- |
| R1.01 | `ref of i32`, `ref of Sample`, `ref of i32?`, `ref of lexicon of text to i64`                                 | all accepted as value types (§3.1.4)                                                                                      | A    |
| R1.02 | `ref of ref of i32`; `ref of view of array of i32`                                                            | compile error naming the excluded target                                                                                  | A    |
| R1.03 | `var n as i32 = 7; var r as ref of i32 = ref to n; value at r = 9`                                            | `n == 9`; a `readonly ref` rejects `value at r = 9`; `unsafe value at p` remains the raw-pointer form only                | A    |
| R1.04 | `var r as ref of i32 = ref to n; n = 4`                                                                       | `value at r` reads `4` (storage reference sees origin reassignment; no freeze, no `taken` mark)                           | A    |
| R1.05 | `var o as i32? = nothing; var r as ref of i32? = ref to o; value at r = 5`                                    | `o has value`; `value at r` reflects the current presence/payload; absent optional is a valid storage target              | A    |
| R1.06 | `ref to "literal"` vs `var s as text = "literal"; ref to s`                                                   | literal yields `readonly ref of text` (writable `ref of text` rejected); stored variable yields writable reference        | A    |
| R1.07 | `ref to make_array()`; `ref to [1, 2]`                                                                        | compile error: temporary is not addressable storage                                                                       | A    |
| R1.08 | `var xs as array of i32 = [1,2,3]; var r as ref of array of i32 = ref to xs; xs = [4,5]`                      | compile error (count-carrying freeze: reassignment, `grow`/`shrink`); `r[1] = 9` allowed and visible in `xs`              | A    |
| R1.09 | `var lex as lexicon of text to i64 = {}; var r as ref of lexicon of text to i64 = ref to lex; "k" in r = 1`   | caller `lex` has `"k"`; `value at r = {}` rejected; `r.elements == lex.elements`                                          | A    |
| R1.10 | Returning a reference parameter; storing a reference in a global; `ref to` a local returned from its function | compile errors (reference never escapes, §3.1.4)                                                                          | A    |
| R1.11 | Passing a reference-typed parameter as `f(x)` vs `f(ref to x)`                                                | `f(x)` is a type error naming `ref to`; `f(ref to x)` compiles; `f(ref to "literal")` compiles for `readonly ref of text` | A    |
| R1.12 | `copy of T` in a type position; `copy of r` at the call site                                                  | type position rejected; `copy of r` yields an owned copy                                                                  | A    |

---

## 8. Open points

### 8.1 Open questions and work items

This section is split by **kind**, so that what blocks approval is
visible at a glance: decisions still to make (§8.1.1), decisions already
taken (§8.1.2), work items (§8.1.3), and nits (§8.1.4). Three statuses are
kept distinct: **design decisions** (settled or open, §8.1.1 / §8.1.2),
**specification completeness** (whether every rule is written down,
§8.1.3), and **implementation readiness** (compiler, interpreter, ABI,
tests, §4.1). Settling the design does not mean the specification is
complete or the feature is implemented.

#### 8.1.1 Decisions still to make

**Blocking Lale 1.0.0:** none --- all 1.0.0 design decisions are settled
and recorded in §8.1.2. The 1.0.0 specification is complete and its
implementation is complete (2026-11-27, with the best-effort stack lowering
finished on 2026-12-20), including compiler OOM robustness; §4.1 is the
historical gap list that drove that work.

**For the ranged-view layer and later versions:**

These questions are **out of scope for this record's 1.0.0 delivery**. The
ranged-view layer is a 2.0.0 deliverable (`roadmap.md` §3.3 item 10); they are
recorded here so the view layer's design starts from a written list, not as
open work of the 1.0.0 contract.

- **Views of `text` / `binary`, and global origins.** Reassignment and
  storage invalidation of `text` / `binary` views lack rules
  comparable to the array rules (§3.5.3). The escape stance for views is
  decided (option B1): a view never escapes the function that creates
  or receives it, the same as a reference (§3.5.5). Option B2 ---
  letting a view of a global escape, because a view follows the descriptor
  and survives growth --- is recorded in §3.5.5 as the principled
  alternative for the view layer to reconsider. Separately, a locally
  held view of a **mutable** global can be invalidated by a call that
  shrinks or reassigns that global, exactly as a reference can (§8.1.2);
  the view layer must either forbid views of mutable globals or add
  cross-function tracking, mirroring the reference rule.
- **A ranged view of a descriptorless origin.** A view of an `inline`
  field (or another origin with no Lale descriptor) needs a descriptor
  that combines a materialised descriptor with range bounds. The form is
  not specified; the view layer must either define it or reject it.
- **A ranged view of a reference value.** A count-carrying reference
  holds a **copy** of the origin's descriptor, so a view of that
  reference would have to point at the copy; its address is stable only
  while the reference variable lives, and reassigning it would silently
  re-point the view. A storage reference addresses the origin slot
  directly, but a view of a storage reference still needs a descriptor
  rule. Forbid views of reference values in 1.0.0 or define the rule for
  each representation.
- **Resizing through a reference --- deferred.** A resizing effect on a
  count-carrying reference could be added later with the capability
  explicit at the call site. 1.0.0 does not have it (§3.1.1, §3.1.4).
- **Multidimensional ranged views.** For a rectangular array, the
  meaning of `m[a to b]` is open: a view of rows `a..b` (shape
  `(b-a+1) × …`), a flattened element range, or rank-1-only. The view
  descriptor is only `{ descriptor, first, last }` (§3.5.3), which does not by
  itself express a rectangular sub-shape. Whether `m[i][a to b]` is
  supported, and how its view is represented, must be decided with the
  view layer (§3.5).

#### 8.1.2 Resolved --- for the record

- **Reference variables --- option (c): allowed, with per-function
  restrictions.** A reference may be held in a variable, assigned
  between references, and passed --- but never returned or stored
  globally (§3.1.4). Because Lale has only two scopes, a reference to a
  local cannot dangle _within_ the function through scoping. For a
  **count-carrying** reference, the invalidating events are early frees ---
  the origin is returned (the local becomes moved-from and its slot is
  reclaimed), reassigned, or resized --- and the freeze rule makes them
  compile errors while the reference is live. A **storage reference**
  addresses a fixed slot, so reassignment of the origin updates that slot
  and does not invalidate the reference (§3.1.4). Both sub-points are settled: a reference is
  **not** implicitly converted to an owning `array of T` --- passing
  one to an owning parameter is a compile error, and the explicit
  spellings are `copy of r` at the call site or a parameter declared
  `xs as ref of array of i32` with `ref to x` at the call site (§3.1.4,
  §3.2.2); and the count-carrying freeze keys on **"non-owning access
  was taken"**, not on liveness. Storage references do not freeze their
  origin (§3.1.4).
- **A non-owning count-carrying access freezes its origin.** While a
  count-carrying reference to an array is live, `grow`, `shrink`, and
  whole-array reassignment of that array are **compile errors**; if the
  reference names an element or field that owns a buffer, reassigning
  that element or field is also a compile error (element-level freeze,
  below). A ranged view freezes `shrink` and reassignment but **survives
  growth** (§3.1.4, §3.5.5). A storage reference (scalar, struct, enum,
  optional, lexicon) does **not** freeze its origin: it addresses a
  stable slot and observes reassignment (§3.1.4). The count-carrying
  reference half is 1.0.0.
- **References to globals --- count-carrying targets are module-private,
  constant-shape only; storage references may target any global.** A
  count-carrying reference (writable or `readonly`) to a global array ---
  or a global `text` / `binary` --- is a compile error **unless the
  global is module-private (internal linkage, not exported or imported)
  and its referenced storage is provably never replaced or resized**,
  including any nested sub-object reached through the reference (a
  jagged row, an array-valued element, or a struct field). The danger is
  not that the global dies; it lives for the whole run. The danger is
  that a `grow` / `shrink` / reassignment --- possibly in _another_
  module, or in a function reached through a call --- would invalidate
  the descriptor copy, and the per-function freeze cannot see a mutation
  hidden behind a call or a module boundary. Exported and imported
  no count-carrying reference may be taken to them in 1.0.0. A
  **storage reference** to a global (scalar, pointer, struct, enum,
  optional, lexicon) is allowed for any global or imported variable,
  including exported ones, because its storage address is stable for the
  whole run and reassignment updates the same slot; it still may not be
  returned or stored in a global.
  A later version may instead track a global's outstanding count-carrying
  references across calls and modules (option (b)) and lift the
  restriction; that relaxation is additive.
- **Returning a reference parameter is rejected (1.0.0).** A `ref of T`
  parameter points at the caller's storage, which the callee cannot
  see, so its origin may or may not outlive the callee. 1.0.0 rejects
  returning a reference parameter --- and, more generally, any reference
  whose origin is not locally proven (an FFI `ref` return, §3.3.2, is
  such an origin). Chosen option (a). Together with
  the previous rule this yields the 1.0.0 invariant: a reference never
  escapes the function that creates or receives it. A later provenance
  / lifetime analysis may relax this --- proving a parameter's origin
  outlives the callee, or expressing it in the signature --- again
  additively.
- **Global initialisers fold fully to static storage.** A module-level
  array's initialiser is a compile-time constant, and the compiler
  emits the **whole value --- its descriptors and every payload --- into
  static storage**, so module load performs no runtime allocation,
  whatever the element type. A global
  `array of text = ["alice", "bob"]` stores the two `text` descriptors and
  their bytes statically; a global `2D array = [[1, 2], [3, 4]]`
  stores one contiguous element block and its shape descriptor
  statically; a global `array of array of i32` stores row descriptors
  and separate row buffers (§2.1.6, §3.1.2). This is a compiler task
  (constant folding), not an element-type restriction; a later `grow`
  or reassignment moves the affected buffer to the heap.
- **A `ref of array` parameter --- element mutation only.** It grants
  neither whole-origin replacement nor `grow` / `shrink`, uniformly
  across origins (§3.1.1, §3.1.4). It also does not permit resizing an
  array-valued element reached through it, or replacing an element or
  field that owns its own buffer (`grow m[1]`, `rows[1] = row`,
  `xs[i] = "new"` through a reference are compile errors). These
  exclusions are what make the rule independent of the call site: a
  callee cannot replace the caller's array or invalidate a reference the
  caller holds. A storage reference to another type writes its target
  through `value at r = v` or a projection (§3.1.4).
- **`ref` is a type only; there is no pass-mode modifier.** LDP-0012
  removes the `ref` parameter modifier: `ref of T` is a type (§3.1.4),
  every parameter is by value, and the caller writes `ref to x` when the
  parameter type is a reference. The grammar therefore needs no
  `ref`-vs-`ref of` disambiguation at a parameter.
- **Rectangular grow value shape mismatch --- a failure.**
  `grow dimension d of m by v` fails (Annex B: fatal) when `v`'s shape
  does not match the new block (§2.1.8). A statically known mismatch is
  a compile-time error. There is no rank-1 count mismatch any more: in
  the value form the value _is_ the count.
- **Binding an rvalue array --- a move (option 3).**
  `var a as array of i32 = f()` moves the call's result into `a`;
  binding an lvalue (`var a = b`, `var a = m[1]`) deep-copies. There
  is no copy elision to permit: the language specifies one allocation
  for an rvalue binding, so abort behaviour is deterministic. This
  matches the move already performed on `return` (§3.1.2).
- **Moved-from detection --- a linear check.** Reading a moved-from
  variable is a **compile error**; cleanup must not free it (§3.1.2).
  The check is small because `return a` is the only move whose source
  is a named variable (an rvalue binding moves a temporary);
  conditional moves are covered by the same definite-assignment-style
  pass.
- **`unsafe decl` --- cleanup-free element types only in 1.0.0.**
  Recursive destruction of an uninitialised element could follow a
  garbage pointer, so `unsafe decl` is restricted to element types
  that need no cleanup --- including a struct or optional that
  contains a cleanup-needing type (§2.1.2).
- **`inline` element types --- the C-compatible set.** The fixed-width
  integers and floats, `byte`, `bool`, `pointer`, or a `type` whose
  layout is verified C-compatible. Excluded: `char` (4 bytes, a
  Unicode code point, not C's 1-byte `char`), `f16` (no portable C
  type in 1.0.0), `text` / `binary`, `T?`, and dynamic arrays
  (§3.2.1). Adding an excluded type later is additive.
- **Empty arrays across the FFI.** A rank-1 array with
  `capacity == 0` has a **null** pointer; after shrinking to zero it may
  retain a non-null buffer when `capacity > 0`. A rectangular array has
  a null pointer whenever any extent is zero. The compiler never calls
  `malloc(0)`. C bindings must guard on `.elements == 0` before
  dereferencing the pointer; a zero-element array has no guaranteed
  non-null dummy pointer (§2.1.3, §4.2.5). A C `(NULL, 0)` result can
  represent a valid empty rank-1 Lale array.
- **`copy` on an FFI return --- only when the foreign side retains the
  original.** A transferred allocation must be declared `ref` and
  released with the library's own function; `copy` is for a getter
  that keeps ownership, because otherwise the program would hold only
  the copy and no pointer with which to release the original (§3.3.2).
  The same rule applies to the text / binary returns
  `copy text of n chars` and `copy binary of n bytes`.
- **Resizing a reference --- always a compile error.** `grow` and
  `shrink` require an owning binding (§3.1.1); a reference is never
  owning, so the attempt is rejected statically regardless of the
  reference's origin (§3.2.3).
- **Nested-array mutation target --- normative.** An indexed
  expression used as an assignment or mutation target designates the
  **stored** element, never a temporary copy from an ordinary read; a
  plain read still yields a value copy (§2.1.8).
- **Array equality --- deep element-wise `==` / `!=`.** `a == b`
  compares the counts, then the elements pairwise, at `O(n)` ---
  consistent with the `O(n)` deep copy of assignment. Elements use
  their own `==` (§3.1.1).
- **Cross-call invalidation --- closed by construction.** Because a
  `ref of array` parameter cannot resize or replace its array, and cannot
  resize an array-valued element reached through it (§3.1.1, §8.1.2), a
  callee cannot invalidate the caller's count-carrying reference or view
  through a parameter. Element mutation is visible but safe. Storage
  references address stable slots and need no freeze. The global case is
  closed separately: a count-carrying global reference is allowed only
  for a provably constant-shape module-private global (§8.1.2), so a
  called function --- in this or another module --- cannot resize it
  behind a live reference. No cross-call analysis is needed (§3.5.5).
- **The family spelling of the address field --- `ptr`.** `text.ptr`,
  `binary.ptr`, and an array's `ptr` use the same field name; the
  layout is unchanged. `pointer` remains the type name and the `.ptr`
  field is read-only.
- **Source properties are `.elements` and `.dimensions`; ABI fields retain `count`.**
  Array source code uses `.elements` for the total element count and
  `.dimensions` for the dimension-count array; `.rank`, `.ptr`, and
  rank-1-only `.capacity` are also read-only properties. The rank-1 ABI field remains
  `count`, with rectangular `count_i` fields, but Lale code cannot access
  those descriptor names directly. `text` / `binary` keep `.chars` /
  `.bytes`. Capacity has the invariants `capacity >= elements`, `grow`
  never decreases it, and `shrink` never increases it; the exact value
  and growth factor remain unspecified. A view uses `.elements` (or
  `.chars` for a `text` view) for its visible range length, and a `text`
  view's `.bytes` is the byte length of that code-point range. A view
  has no `.capacity`.
- **Text / binary references --- freeze and escape in 1.0.0.** A
  reference to a local `text` or `binary` follows the same escape rule
  as an array, and reassigning the origin while the reference lives is
  a compile error (§3.1.4, §3.5.5).
- **Views of array-valued elements --- root freeze.** Taking a
  reference or view of any part of a jagged array (`rows[i]`, an
  `inline` field) marks the root array as `taken`; the root cannot
  grow, shrink, or be reassigned while the access lives (§3.5.3, §3.5.5).
  This replaces the earlier "reject the view when the outer can
  reallocate" proposal.
- **A reference to an element that owns a buffer --- element-level
  freeze (option 1).** A reference such as `ref to xs[i]` --- where
  the element is `text` / `binary` / a nested array --- or
  `ref to s.name` for such a field freezes **reassignment of that
  element or field** while the reference lives: reassigning it
  (`xs[i] = "new"`, `rows[1] = row`, `s.name = "new"`) is a compile
  error. The `taken` mark is therefore tracked per element / field as
  well as per root array; the root-freeze rule above still covers the
  descriptor-moving case. Restricting `ref to` to whole variables was
  rejected because it would lose useful element references; accepting
  the hole was rejected because it is a dangling hazard.
- **Stack lowering --- restricted, not assumed safe.** The "count
  never changes" lowering (§6.1.3) is applied only when the compiler can
  establish that the array's data pointer does not escape the frame;
  otherwise the buffer stays on the heap. It remains best-effort and
  is never a semantic promise, so restricting it cannot change a
  program's meaning. Its accepted risk, the fail-closed rule, and the
  return-path exclusion are recorded in §8.2.4.
- **References and views are distinct --- decided.** `ref of T` is a
  direct pointer to the data and freezes growth, shrinkage, and
  reassignment; `view of T` is a pointer to the origin's descriptor,
  follows reallocation, and freezes only shrinkage and reassignment.
  They are not unified into one type (§3.1.4, §3.5.3).
- **View parameter passing --- descriptor copy.** A by-value view
  copies the descriptor, not the elements (`O(1)`); writes through it
  are visible to the caller. `readonly view` forbids them, and
  `ref of view of T` is rejected. There is no `copy` annotation for a
  view parameter; a view is not implicitly converted to an owning
  array, and the spelling for materialising the viewed elements is
  deferred with the view layer (§3.5.4, Annex A).
- **A declared `readonly` capability --- accepted for 1.0.0.**
  `readonly ref` (and, with the view layer, `readonly view`) is Lale's
  single declared capability modifier. `ARCHITECTURE.md §5.2`'s
  "infer, don't declare" rule concerns a **variable's** mutability,
  which SSA can see; a reference's capability is a property of the
  _handle_, with no single function body to infer it from. The §5.2
  carve-out is recorded in §4.2.1. Scoping the modifier to the FFI
  boundary (the earlier `const ref` position) is rejected as an
  asymmetric spelling.
- **No `ref` / `view` inside an array element type --- transitive.** An
  array element type may not contain a `ref` or `view`, even through a
  struct field (§2.1.12); otherwise an array copy would shallow-copy the
  non-owning values and alias referenced data, bypassing the deep-copy rule. A
  single struct with a `ref` field is still allowed. The excluded pattern
  --- a collection of non-owning values (a list of views, a cache, a
  symbol table, a graph) --- has 1.0.0 workarounds: own the data (deep
  copy), use a raw `pointer` plus a count (unsafe), or index into a shared
  arena (manual). The safe, ergonomic form (generic containers of
  references) is deferred to 3.0.0 with the stdlib container layer (§6.2).
- **`may fail` --- deferred.** 1.0.0 is **abort-only** on array
  failure: a `shrink` larger than the count, a runtime
  initialiser-count mismatch, or an allocation failure aborts with a
  clear message. The opt-in recovery annotation (`may fail`) and its
  error-stack integration are deferred to a later version (Annex B,
  §6.2); adding it later is additive.
- **Descriptor `count`, source property `.elements`.** The ABI keeps
  `count` as the rank-1 descriptor field and `count_i` as rectangular
  per-dimension fields; source code uses `.elements` for the total
  element count and `.dimensions` for the per-dimension counts (§2.1.3,
  §2.1.13, §4.2.4). Diagnostics report `elements`; `size of` loses its `#`.
- **`.elements` and `.dimensions` semantics.** For an array of any rank,
  `x.elements` returns the product of the extents (for a jagged outer
  array, the number of outer elements, not recursive leaf elements).
  `x.dimensions` returns an independent rank-1 array of extent counts. A
  partial index yields a lower-rank rectangular array whose properties
  describe the remaining dimensions; a fully indexed value is a scalar
  and has neither property.
- **Array-based vector and matrix operations.** The specialised vector
  and matrix data types are replaced by the general array family. Their
  supported mathematical operations apply directly to arrays under the
  rank, shape, element-type, and unit contracts in §3.7. Statically
  knowable incompatibilities are compile-time errors; dynamic extent
  incompatibilities are checked at runtime and fail before a result is
  committed. The migration audit remains an implementation requirement
  (§4.2.8), not a reason to retain parallel storage types.
- **The `rank` field is universal; `capacity` is rank-1 only.** Every
  array descriptor stores a `rank` field --- including rank 1 --- so
  `x.rank` is a read-only, runtime-readable value on every array while
  `x.capacity` is a compile error for a higher rank. A rectangular
  descriptor has **no** `capacity` field at all (not a mandatory field
  fixed at 0). Rank remains fixed by the static type; the stored field
  makes it readable, not changeable.
- **`ref to m[i]` on a rectangular array --- allowed, with root freeze.**
  A reference to a row or plane of a rectangular array is a reference
  into `m`'s buffer (not a reference to a temporary copy), and it marks
  the root `m` as `taken` (§3.5.5): `m` cannot grow, shrink, or be
  reassigned while the reference lives. Element writes through the
  reference remain allowed.
- **`grow` / `shrink` dimension selection --- `dimension d of m`.** A
  rectangular array is resized with `grow dimension d of m by <value>`
  (or `by k elements filled with v`) and `shrink dimension d of m by k`;
  a rank-1 array keeps the plain
  `grow m by <value>` / `grow m by k elements filled with v` /
  `shrink m by k`. `d` is a compile-time constant in
  `1 .. rank`, and `dimension` is a contextual keyword.
- **The rectangular `grow` value shape.** The value supplies
  the new block directly: it is a rank-`r` array whose extent along the
  grown dimension `d` is the added extent, and whose extent along every
  other dimension equals the array's current extent in that dimension.
  When the added extent is 1, the
  singleton extent along `d` may be omitted, so the value is written
  as a single `(r-1)`-dimensional slice --- `grow dimension 1 of m by
[7, 8, 9]` adds a row, and `grow dimension 2 of m by [7, 8]` adds a
  column. For a larger added extent it is a rank-`r` array of the new
  block: growing
  dimension 2 (columns) of a `3 × 4` matrix by 2 takes a `3 × 2`
  value, and growing dimension 1 (rows) of a `3 × 4` matrix by 2
  takes a `2 × 4` value. The evaluation order is in §2.1.8.
- **`rank == 0` is invalid.** A scalar is mathematically a rank-0 tensor
  (a 0-dimensional array), but Lale models scalars as primitive types,
  not as arrays; the `array of T` type has rank >= 1 by construction.
  Rank 0 is rejected as a deliberate modelling choice, not a
  mathematical necessity.
- **Zero-length semantics --- decided.** `[]` is the explicit empty
  rank-1 literal; a rectangular zero-product shape preserves every
  extent, has `.elements == 0` and a null `ptr`; zero extents are checked
  before product overflow; a fill with zero elements does not evaluate
  its expression; and a rectangular resize that creates no element slots
  does not evaluate or shape-check its initializer. A zero-element
  rectangular array that becomes non-empty has **no built-in default**
  element value in 1.0.0: the newly added slice must be supplied by an
  explicit initialiser, which is evaluated and shape-checked against the
  new slice (§2.1.8).
- **`determinant` unit with a runtime extent.** `determinant` of an
  `n × n` matrix with element unit `U` has unit `Uⁿ`. Because `n` is a
  runtime value, `Uⁿ` is a static Lale unit only when `n` is a compile-time
  constant; `determinant` therefore requires either dimensionless elements
  (unitless result) or a statically-known `n` (§3.7). A unit-bearing
  determinant with a runtime extent is a compile-time error. Runtime-
  dependent units are not introduced for 1.0.0.
- **`inverse` singularity --- zero pivot, no tolerance.** A matrix is
  singular exactly when elimination produces an exactly-zero pivot;
  `inverse` then returns `nothing`. The computed determinant is **not**
  the test --- a zero determinant can result from underflow for an
  invertible matrix --- so "singular" is defined operationally by the
  pivot, not by the determinant (§3.7). No tolerance is applied, and a
  near-singular (ill-conditioned) matrix with non-zero pivots is not
  detected in 1.0.0 (§3.7). This is the same rule LAPACK's `DGETRF` /
  `DGETRI` use; the interpreter and AOT backends implement one
  elimination (partial pivoting, deterministic tie-break) so the
  zero-pivot test is unambiguous.

#### 8.1.3 Work items

- **The compiler and documentation work** listed in §4.2 — **✅ applied**
  (2026-11-27).
- **Copy-cost warning wording** — **✅ done**: the §1 warning that a by-value
  array parameter deep-copies at every call suggests only the 1.0.0
  alternatives --- `copy`, `ref`, and `readonly ref` --- and does not
  mention `view` (§1, §3.1.4).
- **`roadmap.md` / `TODO.md` coherence** — **✅ done**: the §4.2.8
  re-adaptation brought `roadmap.md` §3.2 row 16 and `TODO.md [T-038]` into
  line with the full array model.
- **Possible freeze-rule relaxation (`drop r`).** An explicit release
  annotation that ends a reference's freeze --- so the origin may grow or
  shrink once the reference is no longer needed --- is a candidate future
  enhancement, not a 1.0.0 feature; 1.0.0 keeps the conservative `taken`
  mark (§3.1.4, §8.1.2).
- **Consuming release for foreign buffers (deferred).** A release
  operation that consumes a `ref of T` --- so the compiler can reject
  use-after-release by definite assignment --- is a candidate future
  enhancement for FFI buffers; 1.0.0 uses the warning-based contract of
  §3.3.2.
- **The elimination trace hook (`--dump-pivots`, §7.8 P1.12).** ✅ Implemented
  2026-11-22: a test-only interpreter flag (`lale run --dump-pivots`, hidden
  from `--help`) that prints the full elimination trace: each pivot selection
  `(column, pivot_row, pivot_value)` and each elimination update
  `(i, j, new_value)`. It makes the pivot rule directly assertable (NaN and
  tie cases are not observable from the result) and, once an AOT backend
  exists, lets the harness diff the backend's trace against the interpreter's
  bit-for-bit. It is a test facility, not a language or implementation
  obligation.

(The owned / reference operation matrix is now written down as §3.1.5, and
the IR spelling of the dynamic array is settled as `array<i32>` in
§4.2.6.)

#### 8.1.4 Nits

- **`grow` plus `fill` stated the amount twice.** ✅ Resolved 2026-11-20:
  the count no longer appears twice. A list supplies its own count
  (`grow xs by [7, 8]`), and a uniform fill states it once in the clause
  (`grow xs by 3 elements filled with 0`); the explicit-count form is gone
  (§2.1.8).

### 8.2 Rationale for settled design decisions

This section records the reasoning behind the design decisions taken while the
1.0.0 array layer was implemented and reviewed on 2026-11-27. It is explanatory,
not an additional source of requirements: the rule itself lives in the section
cited in each item. The records that originally held these arguments have been
retired, so the reasons are kept here for future readers and for anyone who
revisits an alternative.

#### 8.2.1 Language rules settled in review

**D1 --- A reference requires an addressable origin (superseded by LDP-0012).**
The review found that `bump(get())` compiled when `bump` took a `ref` parameter;
the parameter was bound to the temporary returned by `get()`, every write went
into that temporary, and the caller's array stayed unchanged with no diagnostic.
The 1.0.0 rule required an addressable argument. Under LDP-0012 the pass-mode
modifier is gone: a reference argument is written `ref to x`, and `ref to`
itself requires an addressable origin (a variable, field, element, array
subobject, or a literal whose static bytes are read-only). A call result, an
array literal, `value of …`, and any other temporary are rejected at the `ref
to` expression with a located diagnostic (§3.1.4).

**D2 --- Any integer type may index an array.** The review found two problems
together: a non-integer index such as `f64` reached IR generation and caused an
internal compiler error instead of a diagnostic, and every integer type was
accepted even though §2.1.4 said an index is `u64`. The choice was between
restricting indices to `u64` and migrating `examples/complex.lale` (which uses
`loop var i as i32`) and ordinary loop counters, or accepting any integer type
and documenting the widening. Any integer type was chosen: the canonical fixture
and normal loops index with `i32`, so a `u64`-only rule would force a cast at
every loop, and the index is widened to the comparison width in any case. A
non-integer subscript is now a located semantic error, and `byte` is named as a
raw octet rather than a number, so it is not a subscript type either (§2.1.4,
`lale.md`).

**D3 --- A statically zero `grow … elements filled with` is a compile error.**
The review found that a declaration rejected a statically zero fill but the
matching `grow xs by 0 elements filled with v` was accepted and treated as a
no-op. The question was whether to make `grow` an error like a declaration, or to
amend §2.1.8 and document the no-op, including the asymmetry. Making it an error
was chosen because the same situation should get the same answer in both places:
a fill with no element to fill can never run, and silently accepting one hides a
mistake. The runtime-zero case is unchanged: when the count is zero only at run
time, the `grow` is a no-op and the fill expression is not evaluated, because
the language cannot reject what it cannot know before the program runs
(§2.1.8).

**D4 --- Optional targets are storage references (superseded by LDP-0012).**
LDP-0003 rejected a `ref` parameter of an optional array and `ref of array of
T?` because an absent optional had no descriptor to copy and its presence could
change under the reference. Under LDP-0012/this record, an optional target uses
the **storage-reference** representation: the reference addresses the optional's
storage slot, so the current presence and payload are observable and assignment
follows the ordinary optional wrap rule. The rejection is removed; the rule is
stated in §3.1.4 and §2.1.2.

**D5 --- Fix the two ownership defects; do not record them as 1.0.0
deviations.** Two external reviewers found that storing a value from ordinary
storage into a struct field did not copy it and did not release the overwritten
field, so the two locations shared a buffer and the old buffer leaked; and that
an enum destructor treated a variant payload as a single `text`, so a struct
payload with two `text` fields released only the first. Both violate the
ownership table in ordinary (non-failing) execution --- assignment from an
lvalue is meant to deep-copy, and every owned buffer is meant to be released
exactly once. The alternative was to add explicit "known 1.0.0 deviations" to
the proposal. The defects were fixed instead, because a written exception would
weaken the central promise of the deep-copy design for the sake of shipping a
known-wrong assignment. Field assignment now copies a stored owning value and
releases the overwritten field, and enum destruction loads the active variant
and walks each owning payload field (`TODO.md` [T-054] and [T-055]).

**D6 --- Enforce semantic rules in dependency modules; do not scope the claim to
single-module programs.** The review showed that a module imported with `use`
could export `fn leak() returns ref of array of i32` returning `ref to` a local
array without any diagnostic: the dependency module's semantic errors were
dropped, so the escape, freeze, unit, and element-type rules could be bypassed
by moving code into another file. The alternative was to leave the rules
unenforced there and change §8.1.2's "closed by construction" claim to apply
only within one module. Fixing the diagnostic collection was chosen because
otherwise a safety guarantee would depend on how a program is split into files,
and a caller in another module cannot see where an invalid reference came from.
Each module's errors and warnings are now reported against that module's own path
and stop compilation (`TODO.md` [T-045]). The argument that no cross-call
analysis is needed now holds across module boundaries too.

**D7 --- Accept the proposal after the blocking review gate closed.** The
question was when the front matter should move from `draft` to `accepted`:
immediately, with a note that implementation was still open, or once the
release-blocking findings were closed. The gate closed on 2026-11-27, so the
proposal was accepted then, with the decided date set. `implemented` stays `null`
because the proposal as a whole includes the 2.0.0 view layer; the trailing
_Status notes_ section records what the 1.0.0 delivery includes. Keeping the two
acts apart --- approving the design, and declaring the implementation finished
--- is the reason for the two fields.

**D8 --- The descriptor layout is version-scoped, not promised across compiler
versions.** The question was whether 1.0.0 should promise that a struct or array
descriptor laid out by one compiler version keeps the same bytes in a later one.
It does not: the ABI specification states the layout invariants for the emitting
compiler --- pointer width, alignment, padding, endianness, the descriptor
fields, and allocator ownership --- so code built with the same toolchain
interoperates with C. A cross-version promise was rejected because there is only
one implementation to test it against; a promise that cannot be checked could
mislead a foreign library. This is tracked as `TODO.md` [T-057]
(`ABI_SPECIFICATION.md` §3.2).

**D9 --- Assigning a non-optional value to an optional scalar wraps it.** The
review found that `o = 5 as i32` on an `i32?` variable cleared the optional,
while `var o as i32? = 5 as i32` wrapped the value --- so initialisation and
assignment disagreed, and the assignment silently lost the value. The choices
were to wrap, to reject the assignment, or to document the clearing. Wrapping was
chosen because it makes assignment follow the same rule as initialisation and
keeps existing-looking code correct; rejecting would force an explicit optional
spelling at every assignment for no gain, and documenting the clear would
preserve a silent wrong result. The wrap applies at every assignment site: a
variable, an imported global, an array element, a struct field and a nested
field path, and a storage reference (§2.1.2; `ARCHITECTURE.md` §5.17; `TODO.md`
[T-056]).

#### 8.2.2 Proposal inconsistencies resolved during implementation

**C2-1 --- The rectangular out-of-bounds message is always the list form.** §2.1.4
requires a rectangular access to list every index against every extent, for
example `index=[2, 5], dimensions=[3, 4]`. The Z2.03 acceptance row, for
`no_columns[1][1]` on a `3 by 0` matrix, instead quoted the rank-1 form
`index=1, elements=0`. The two could not both be produced by one access. The row
was restated in the list form, and every quoted diagnostic uses the same
separator, so Z2.03 reads `index=[1, 1], dimensions=[3, 0]`. The alternative ---
changing §2.1.4 so a zero failing extent keeps the rank-1 form --- was rejected
because the message would then depend on the value of the extent and would
disagree with Z2.04 and the other matrix rows.

**C2-2 --- The unit follows the element-creation clause.** The proposal and the
user guide showed the unit before the extent (`array of f64 in <m> of 10 ...`),
but that order does not parse. The grammar reads the unit as a suffix of the
declaration after the element-creation clause:
`var positions as array of f64 of 10 elements filled with 0 in <m>`. The
documents were moved to the accepted order; the grammar did not change. The
alternative --- accepting the unit before the extent --- was rejected because the
unit is a declaration suffix, not part of the type: each variable, field,
parameter, and return type parses its own trailing `in <unit>`, so a unit inside
the array type would have to be carried back out of the type through the AST and
every consumer, and both orders would then parse with no canonical spelling. The
§7 fixtures already used the trailing order.

**C2-3 --- `#unit of` accepts an expression.** Several notes said
`#unit of determinant(m)` was not expressible and that `#unit of` failed on
anything except a global or a member field, but the probe showed both
`#unit of determinant(m)` and `#unit of (a dot b)` work. The entries quoted
wording that a fix in the same increment had already replaced. The record was
corrected, the implementation issue `TODO.md` [T-046] is closed, and
`p1_10_determinant_unit_is_static_for_a_fill` pins the expression form. A
re-probe found no residual limitation: a local scalar, an array element, a
parameter, a call returning a unit-bearing array, a `determinant`, and a dot
product all resolve. The one nearby rejection is a different rule ---
`determinant` of a unit-bearing matrix with a runtime extent is rejected because
its result unit would not be static (§3.7), not because of `#unit of`.

**C2-4 --- Stale statements in the retired implementation notes.** A number of
sentences in the working notes described earlier behaviour: a non-constant
global initialiser that had become an error, jagged global arrays that had become
foldable, a fill whose count appeared twice, a root-freeze rule that omitted
`grow`, and a rectangular partial index called a view although §2.1.7 makes it
an lvalue. They were corrected against the implemented rules, and the rules
themselves live in this proposal and in `ARCHITECTURE.md`; nothing in this
category changed the language.

**C2-5 --- `elements` and `dimensions` are ordinary field names.** An early note
claimed those two names were reserved for the array properties. The actual rule
is type-directed: there are no reserved words, a user field named `elements` or
`dimensions` is ordinary storage, and only an array operand reads the property
(§2.1.9, §2.1.13). The test asserting the old rule was replaced by
`test_elements_and_dimensions_fields_are_allowed`.

#### 8.2.3 Rules the proposal was silent on and now records

**C3-1 --- A module-level `unsafe decl` must have a zero-product shape.** Module
storage is static data, so a nonzero uninitialised payload would have to be
allocated when the program loads, which §2.1.6 forbids. The implementation
rejects `unsafe decl xs as array of i32 of 5 elements` at module scope and tells
the programmer to declare it inside a function; a zero-product shape such as
`unsafe decl m as 2D array of i32 of 3 by 0 elements` is accepted because it has
no element slots. §2.1.2 now states the rule with both examples, and the stale
`lale.md` example was corrected. The alternative --- a static descriptor with a
null payload --- was rejected because the descriptor would report an element
count it cannot address.

**C3-2 --- Optional arrays have a written construction and ownership surface.**
The proposal used `array of T?` as the result of `inverse` and as the operand of
a conditional `grow`, but it did not say how optional arrays are built, copied,
moved, or cleared; those rules existed only in the implementation. §2.1.2 now
states construction: `nothing`, an owning array wrapped automatically, the `?`
binding to the outermost array, `has value` / `value of`, the accepted positions
(locals, globals, by-value parameters, returns, struct fields), and the §2.1.6
rule for globals. §3.1.2 states the ownership rules: an lvalue is copied, an
rvalue is moved, reassignment releases the previous payload, `nothing` clears
the optional, destruction follows the ordinary ownership rule, and
`ref of array of T?` is rejected. Equality with `nothing` (`==`, `!=`, either
operand order) lowers to the presence tag for any `T?`; `nothing` compared with
a non-optional operand is a semantic error. Declaring optional arrays a general
feature outside this proposal was rejected because §3.7 and Annex B already
depend on the type.

**C3-3 --- `/` is scalar-only; `⊘` is the element-wise quotient.** The proposal
listed component-wise `+` and `-` as examples and said `*` between two arrays is
not element-wise, while the implementation had made `+`, `-`, `*`, `/`, and `%`
element-wise. The resolution keeps `+`, `-`, `%`, and `⊘` (Hadamard division, each
element divided by the matching element), keeps scalar `*` and matrix
multiplication separate, and withdraws `/` between arrays: `a / b` is a semantic
error that names `a ⊘ b`. The reason is that a slash between two arrays is
ambiguous --- readers cannot tell whether it means element-wise division or a
matrix solve such as `A * inverse(B)` --- and documentation alone would leave
that ambiguity in place. Giving the pointwise quotient its own operator removes
it structurally; `%` stays element-wise because it has no matrix counterpart and
is unambiguous. The rule is documented in §3.7, `lale.md`, and
`ARCHITECTURE.md §5.20`, with parser, semantic, runtime, unit, and zero-divisor
tests. Removing both `/` and `%` was rejected because `%` is unambiguous.

**C3-4 --- An array in an enum variant follows the ordinary ownership rules.**
After enum payloads moved to a tagged-union representation, a variant payload
can hold an array, and a fill can accept a variant value without an `as`
conversion. The proposal did not discuss enums there. §3.1.2 now states that a
variant payload follows the ordinary copy, move, and destruction rules; the
typed-context acceptance is the fill's ordinary rule --- the element position
supplies the enum type --- not an array-specific surface.

**C3-5 --- The C-ABI type set is published.** An `export C fn` has no marshalling
layer: the declaration is the C signature, so every parameter and return must
have a C layout. The implementation permits fixed-width integers and floats,
`byte`, `bool`, `pointer`, and a non-recursive struct whose every field is
allowed (an `inline array` field is checked through its element type). It
rejects dynamic arrays, `text`, `binary`, `T?`, enums, references and views,
`f16`, `char`, an empty struct, and a struct with an owning field. The reasons
are layout and ownership: a dynamic array, `text`, and `binary` are descriptors;
`T?` is a packed presence struct; an enum is a tag plus a payload; a reference
is a non-owning Lale value; `f16` has no portable C type; Lale `char` is a 4-byte Unicode
scalar value rather than C's 1-byte `char`; and an owning field's buffer may
only be freed by Lale's allocator. The import direction differs: `import fn` maps
C types in, marshals `text`/`binary`, and returns arrays, `text`, and `binary`
through the `ref`/`copy` descriptor contracts. §3.3 now publishes the full
allowed and rejected enumeration with the reason for each and points to
`ABI_SPECIFICATION.md §4` for byte layout; `lale.md` keeps the user-facing
summary.

#### 8.2.4 Stack lowering, its accepted risk, and the memory model

**Stack lowering is restricted to arrays that cannot escape the frame.** The
optimisation of §6.1.3 places a local array's elements in a frame slot instead
of on the heap only when the compiler can show that the data pointer cannot
outlive the frame. The preceding sections specified the optimisation but not the
failure it must avoid; the reasoning is recorded here. A lowered descriptor
points into the current call's stack frame. If a pointer or descriptor derived
from it survives the return --- stored in a global or suite variable, returned,
passed to FFI, converted to a raw `pointer`, or exposed through an `inline`
field --- a later read or write reaches memory that belongs to a finished call.
That is silent wrong behaviour (or a crash), not a compile error, and unlike an
unlowered array the result is unsafe.

**The risk is accepted, and the analysis fails closed.** The risk is accepted
because the lowering is an optional optimisation that never changes a program's
meaning as long as the escape analysis is conservative. The compiler clears the
lowerability flag on every known escape, resize, or whole-array write route:
`grow`, `shrink`, whole-variable reassignment, a runtime-count initialiser,
`.ptr`, `pointer to`, `ref to`, a `ref` argument, storing the array into an
`inline` field, a return, a loop-body declaration, a global or suite store, and
a copy binding. The analyzer must clear the flag on any route where the array's
whole value moves or its storage can change; code generation then re-checks
eligibility and folds the count itself, and keeps the heap on any doubt. Every
route has a dedicated fixture. Element writes to the lowered array itself
(`a[i] = v`, compound element writes) do not clear the flag: the count is
unchanged, the slot stays, and owning elements are still destroyed exactly once
when the frame ends. A frame slot is never freed by the heap deallocator; its
`Destroy` clears the pointer and the frame cleanup reclaims the slot after the
element destructors have run. The alternative --- leaving the optimisation
unimplemented --- was rejected because a fail-closed optimisation with full
fixtures is safe and useful; the alternative failure --- trusting an incomplete
escape analysis --- is the risk this decision accepts and mitigates.

**A returned local stays on the heap.** The §6.1.3 argument assumes that
returning an array materialises a heap copy, but the current return path
**moves** a local array's payload out of the frame (an ownership transfer with no
copy). A returned local therefore clears the lowerability flag and keeps the
heap form. This is deliberate: lowering a returned local under the current
return path would let the descriptor point into a frame that is being left. If
the return path is later changed to match the heap-copy assumption, this
exclusion can be revisited; until then the assumption must not be relied on.

**Nested struct fields are flattened to ABI offsets in the memory model.** The
proposal requires a write through a reference to a nested `inline` field to
reach the origin (§3.2.3). The interpreter originally stored a struct-typed field as
one aggregate entry, so a nested `inline` field had no address of its own: a
view was built over a copy in the frame and writing through it changed only that
copy. The memory model now lays an ordinary struct-typed field out at its ABI
offset and flattens its fields recursively when storing, reconstructing the
value when loading. Enum slots are the deliberate exception: their payload
fields are kept whole in the word representation that the `switch` binding and
the destructor read. This makes a nested inline view address the origin --- both
`ref to o.inner.values` and the implicit reference from an inline read write
through --- and makes byte-level FFI layout agree with the value model at every
level. The alternative, rejecting a nested inline write, would contradict §3.2.3
and break a valid C-layout struct.

## Annex A --- View parameter passing (resolved)

A view is a non-owning **descriptor value**: `{ descriptor_ptr, first, last }`.
Passing it by value copies that value (the descriptor), not the
elements. The cost is `O(1)`; the callee still views the caller's
storage, and writes through it are visible to the caller.

```lale
var data as array of i32 = [10, 20, 30, 40, 50]
var mid as view of array of i32 = data[2 to 4]

fn sum_view(xs as view of array of i32) returns i32
    // xs is a copy of the descriptor; it still views data[2..4]
    ...
end fn

fn bump(xs as view of array of i32) returns nothing
    loop var i as u64 from 1 to xs.elements
        xs[i] = xs[i] + 1      // writes into data
    end loop
end fn
```

- **By value:** `O(1)` descriptor copy; no element copy; writes are
  visible to the caller.
- **`readonly view of T`:** the same `O(1)` copy, but no writes
  through the holder.
- **`ref of view of T`:** a **compile error**. A view is already
  non-owning, and references to views are rejected. Use
  `readonly view` to forbid writes.
- **No `copy` annotation.** A plain by-value view parameter already copies
  the descriptor, so `copy` would add nothing. A view is not
  implicitly converted to an owning `array of T`. `copy of` is the
  call-site operator that materialises an owned copy of a
  **reference** (§3.1.4); whether it should also materialise a **view**
  (a sub-range --- a shape change) is deferred with the view layer.

This closes the former Option P / Option R fork: the parameter keeps the
view type, and there is no hidden materialisation. The explicit
owned-copy path is deferred with the view layer; `copy` is not an
acknowledgement on a view parameter.

## Annex B --- Fallible allocation and resizing

Array construction, `grow`, and `shrink` can fail. This annex specifies
the failure causes and the **1.0.0 behaviour: fail fast**. Recoverable
failure (`may fail`) is deferred to a later version; the sketch below is
kept so the deferred design is not lost.

### The failure causes

1. **A negative amount cannot arise.** The amount is
   `u64 in <elements>` and Lale has no implicit numeric conversion, so
   a negative literal is a compile-time type error and a runtime
   negative value is not expressible (§2.1.8). `grow` / `shrink` never
   silently reverse direction.
2. **A `shrink` amount larger than the resized extent.** For a rank-1
   array or jagged row, `shrink xs by n` with `n > xs.elements` is a
   failure --- it never silently underflows the stored `count`. For a
   rectangular array, the amount is compared with the selected
   dimension's extent, not the total `.elements` value. A **constant**
   violation is a compile-time error when the relevant extent is known
   at compile time; a runtime violation is a runtime failure.
3. **An allocation failure (out of memory).** An array literal, a
   positive-count `fill`, a `copy` return, or a deep copy may need to
   allocate; rank-1 `grow` may need a larger buffer; and a rectangular
   shape-changing `grow` or `shrink` whose result has a nonzero element
   count needs a new buffer. If allocation cannot be served, that is a
   failure. Rank-1 `shrink` does not allocate, and a rectangular resize
   whose result has a zero extent does not allocate a payload buffer.
4. **A rectangular grow value whose shape does not match.** For
   `grow dimension d of m by v`, a value whose shape does not match the
   new block causes a failure (§2.1.8, §8.1.2); a statically known
   mismatch is a compile-time error. The zero-extent rules in §2.1.8 take
   precedence and skip value evaluation and shape checking in the
   specified cases.
5. **A zero-to-non-empty resize without a matching initialiser.** A
   rectangular resize that changes a zero-element array into a non-empty
   array must be supplied an explicit initialiser for the newly added
   slice; Lale 1.0.0 has no built-in default element value. If the
   initialiser's shape does not match the new slice, the resize fails
   before the target is modified. If static shape analysis proves the
   mismatch, it may be rejected at compile time; otherwise the failure
   is detected on the runtime path (§2.1.8).

An amount of **zero** is neither: `grow xs by 0` and `shrink xs by 0`
are **no-ops**.

A **huge amount** --- for instance a negative `i64` reinterpreted as
`u64` through `unsafe bitcast` --- is not a signedness hole: it becomes
an enormous allocation that fails as an out-of-memory abort (cause 3),
never a silent negative growth. The wrap-around is the intended,
`unsafe`-gated behaviour.

### Default: fail fast

A failure **aborts** the program with a clear message, and the target
array is left unchanged up to the abort (it is never corrupted). An
array-initialising `var` aborts before the variable is bound. There is
no recovery annotation in 1.0.0.

```lale
grow xs by [7, 8]       // if this cannot be done, the program aborts
shrink xs by 3          // if xs has fewer than 3 elements, the program aborts
```

### Deferred: opt-in recovery (`may fail`)

The **`may fail`** annotation (a contextual two-word form, meaningful on
`grow` / `shrink` and on an array-initialising `var`) is **not part of
1.0.0**. The deferred design is:

- `grow` / `shrink`: the target is left **unchanged** --- a **no-op**;
- a `var` construction: the variable is bound to an **empty** array
  (see below);
- an **error is recorded on the error stack**
  (`ARCHITECTURE.md §5.18`);
- the **program continues**.

```lale
// Deferred — not valid in 1.0.0.
grow xs by [7, 8] may fail   // on failure: xs unchanged, an error recorded, execution continues
shrink xs by n may fail          // n larger than xs.elements → no-op + error
```

**Construction is fallible too.** The same deferred rules would cover an
allocation performed by an array-initialising declaration:

```lale
var xs as array of i32 of 1000000 elements filled with 0 may fail
```

On failure, the error would be recorded and `xs` bound to an **empty**
array (count 0, capacity 0), so the variable is definitely assigned and
execution continues. This is the declaration equivalent of the no-op
rule for `grow` / `shrink`. In 1.0.0, a construction that cannot
allocate aborts before the variable is bound.

The annotation is **declarative, not a command**: it states that the
operation may fail, rather than naming an action to take. It is also
**distinct from `?`**: `?` propagates an absent optional _out of the
enclosing function_ (an expression concern), whereas `may fail` would
tolerate a failure _of this statement_ and let execution continue in
place. The error stack would make a tolerated failure inspectable
(`has errors` / `last error`), so a program could react to a failure it
chose to survive.

### Conditional growth: an optional initialiser

A `grow` whose **value** evaluates to `nothing` is **skipped** --- no
failure is involved:

```lale
grow xs by try_read(n)   // try_read returns array of i32?; `nothing` ⇒ the grow is skipped
```

This is the single-statement way to grow _conditionally_. With `if` /
`when` (statements), a guard block is usually clearer:

```lale
when extra > 0
    grow xs by read_extra(extra)
end when
```

Because a negative amount cannot arise (an amount is a `u64` element
count, §2.1.8), such a guard is **not required for safety**
--- the language never silently grows by a negative amount --- it is a
matter of intent.

### Interaction with nested arrays and partial copies

`grow` on a nested array follows the same rules for the inner array and
leaves the outer array untouched (§2.1.7). If a deep copy must allocate
several buffers and an allocation fails partway, the buffers already
allocated for the copy are released before the program aborts ---
cleanup itself must never double-free or leak.

### Deferred design questions

- **Warn when a `may fail` error is never consulted.** As with the
  aggregate-copy warning, a `may fail` operation whose error is never
  read before the function returns could be flagged.

## Status notes

- 2026-12-21 — Draft created as the complete restatement of LDP-0003 under the
  Option B (full unification) decision recorded in LDP-0012: `ref` is no longer
  a parameter pass mode; `ref of T` covers all value types except `ref` and
  `view`; caller-side aliasing is explicit through `ref to x`; and the general
  reference operations and lifetime rules in §3.1.4 replace the earlier
  count-carrying-only reference rules. LDP-0003 remains accepted and frozen until
  this record is accepted; on acceptance LDP-0003 becomes `superseded`.
- 2026-12-23 — Accepted by Kağan Kayal (decided 2026-12-23). LDP-0003 is
  superseded by this record. Implementation remains pending further testing, so
  `implemented` stays `null`.
