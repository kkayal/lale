<img src="lale-logo.jpg" align="right" alt="Lale logo" width="200">

# Advanced Lale Programming

This guide collects advanced techniques and idioms for Lale programmers who are already comfortable with the basics in [lale.md](lale.md).

> **Terminology:** Terms in this guide follow the [Lale Terminology](terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the lower-level terms used here and in the design records — variable, binding, storage slot, descriptor, reference, origin, copy, and move — read it. The terminology guide is non-normative for language rules; the user guide and LDPs remain authoritative.

## Visitor Pattern: Data and Operations

In object-oriented languages such as Java, C#, or C++, the **Visitor Pattern** is a common technique for keeping a data structure separate from the operations performed on it.

For example, a program that works with geometric shapes may need to:

- calculate an area,
- calculate a perimeter,
- print a description,
- export the shape to a file,
- draw it on the screen.

The classic Visitor Pattern stores the data in one place and implements each operation in a separate visitor class. Lale solves the same underlying problem with three simpler ideas:

- **enums** describe the data,
- **functions** describe the operations,
- **`switch`** dispatches on the actual data variant.

### Defining the Data

```lale
enum Shape
    Circle(f64)
    Rectangle(f64, f64)
    Triangle(f64, f64)
end enum
```

A `Shape` holds one of three variants. The enum contains only data — it knows nothing about areas, descriptions, or any other operation.

### Adding an Operation

```lale
fn area(shape as Shape) returns f64
    switch shape

    case Circle(radius):
        return 3.14159265359 ⋅ radius²

    case Rectangle(width, height):
        return width ⋅ height

    case Triangle(base, height):
        return 0.5 ⋅ base ⋅ height

    end switch
end fn
```

The function examines the shape and performs the calculation for the matching variant.

### Adding Another Operation

```lale
fn description(shape as Shape) returns text
    switch shape

    case Circle(radius):
        return "Circle with radius {radius}"

    case Rectangle(width, height):
        return "Rectangle {width} ⋅ {height}"

    case Triangle(base, height):
        return "Triangle {base} ⋅ {height}"

    end switch
end fn
```

Notice that the `Shape` enum did not change.

### Using the Functions

```lale
var shape as Shape = Circle(5.0)

write description(shape)
write "Area: {area(shape)}"
```

```text
Circle with radius 5
Area: 78.53981633975
```

### Why This Matters

Adding an operation is just adding a function — the data structure stays unchanged. Responsibilities stay clear:

- **Enums describe data.**
- **Functions perform work on that data.**

### Comparison with the Classical Visitor Pattern

The visitor pattern usually requires interfaces, virtual methods, visitor classes, and `accept()` methods. Lale reaches the same separation with ordinary functions and `switch`, which is simpler and easier to read.

### Adding a Variant Is Also Safe

The visitor pattern has a famous trade-off called the **expression problem**: adding an operation is easy, but adding a new data variant usually forces every operation to be updated.

Lale turns that trade-off into a safety net. The `switch` statement must be exhaustive over an enum, so adding a variant makes the compiler list every `switch` that needs a new case:

```text
Switch is not exhaustive: missing variant(s) 'Square' of enum 'Shape'. Add the missing case(s) or a default case.
```

That is exactly the change a developer must make, reported precisely instead of discovered at run time.

### Notes on the Example

- `⋅` (U+22C5) is Lale's dot multiplication operator; `*` works too.
- `radius²` uses a superscript digit as a power operator. This is valid in Lale

## Pointers and References: Why Lale Has Both

Lale has two non-owning ways to reach a value that someone else owns: `pointer`
and `ref of T`. At first glance they look like the same idea written twice — both
are 8-byte values that point at data, both are created from a stored place
(`pointer to x`, `ref to x`), neither owns its target, and neither is meant to
leave the function that creates or receives it. That similarity is real, but it
is only surface-deep. The two types sit on opposite sides of Lale's safety
boundary:

- a **`pointer`** is a raw address: untyped, with no length or shape, used
  through `unsafe` operations, and the type of the systems and C boundary layer;
- a **`ref of T`** is a typed, safe, length- and capability-carrying reference
  value at the language level.

This chapter explains what each form guarantees, why one cannot replace the
other, and — in particular — why raw pointers cannot completely cover
references as function parameters.

### What the Two Forms Share

| Property                       | `pointer`                      | `ref of T`                         |
| ------------------------------ | ------------------------------ | ---------------------------------- |
| Size in memory                 | 8 bytes on a 64-bit host       | 8 bytes                            |
| Ownership of the data          | None; the origin still owns it | None; the origin still owns it     |
| Created from                   | `pointer to x`                 | `ref to x`                         |
| Payload copied on creation     | No                             | No                                 |
| Allowed to escape its function | No (per-function rule)         | No (per-function rules)            |
| Operations require `unsafe`    | Yes, on every dereference      | No; `value at r` is safe and typed |

Those shared properties make the two concepts look interchangeable. Everything
that distinguishes them is about **what the compiler knows and checks** when the
value is created and used.

### What a Reference Carries That a Pointer Does Not

| Dimension               | `ref of T`                                                                                                                                     | `pointer`                                                                                                     |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| Target type             | `T` is part of the type; `value at r` is typed                                                                                                 | Opaque; the type is supplied at the use site (declaration context or `unsafe bitcast`)                        |
| Length and shape        | Count-carrying targets (`array of T`, `text`, `binary`) carry a copy of the target's descriptor: `rank`, `count`, `capacity`, `bytes`, `chars` | Address only                                                                                                  |
| Access                  | `r[i]`, `r.field`, `r.field = v`, `r[i] = v`, `.elements`, `.bytes`, `.chars`, `write r`, and lexicon key operations; safe and bounds-checked  | Only `unsafe value at p`; no typed projections and no bounds checking                                         |
| Write permission        | `readonly ref of T` denies every write through the holder                                                                                      | No read-only form                                                                                             |
| Valid origin            | Must designate a live stored value; `ref to` rejects temporaries, and a reference cannot be null                                               | May be `null`, an `allocate` result, an FFI address, or an arbitrary address computed with pointer arithmetic |
| Freeze and invalidation | Taking a count-carrying reference freezes `grow`, `shrink`, and reassignment of the origin for the rest of the function (compile error)        | No freeze; resizing an array silently leaves the pointer dangling                                             |
| Escape checking         | Type-aware; rejects returning or globally storing a reference, a reference to a local, and a reference parameter                               | Per-function and syntactic; documented gaps through aliases, struct fields, and call boundaries               |
| C boundary              | No C representation; rejected in `import fn` / `export C fn` signatures                                                                        | Maps to `void*`; the required form at the C boundary                                                          |
| Bit reinterpretation    | Not supported                                                                                                                                  | `unsafe bitcast`                                                                                              |

#### Typed Access Without `unsafe`

A reference is used like the value it points at. For a reference to an array or
text, the descriptor operations read naturally through the reference:

```lale
fn total(xs as readonly ref of array of i32) returns i32
    var sum as i32 = 0 as i32
    loop var i as u64 from 1 to xs.elements
        sum = sum + xs[i]
    end loop
    return sum
end fn

var xs as array of i32 = [10, 20, 30]
write total(ref to xs)     // 60
```

A storage reference to a scalar supports safe read and write through `value at`,
and projections through the reference are lvalues:

```lale
fn bump(x as ref of i32) returns nothing
    var current as i32 = value at x
    value at x = current + 1 as i32
end fn

var n as i32 = 21
bump(ref to n)             // n is now 22
```

A raw pointer gives neither the target type nor the safe access. The same two
operations are possible, but every access is `unsafe` and the type comes from
the surrounding context, not from the pointer:

```lale
fn bump(p as pointer) returns nothing
    var current as i32 = unsafe value at p
    unsafe value at p = current + 1 as i32
end fn

var n as i32 = 21
bump(pointer to n)         // works, but the write is unsafe and untyped
```

For a scalar, that difference is an inconvenience. For an aggregate it is a
capability gap, as the next sections show.

#### Two Representations, Chosen by the Target Type

A reference value is always one 8-byte pointer, but what it designates depends on
its target:

- **Count-carrying targets (`array of T`, `text`, `binary`)** — the reference
  carries a **copy of the target's descriptor**: `{ptr, rank, count, capacity}`
  for a rank-1 array, `{ptr, rank, count_1 … count_r}` for a rectangular array,
  `{ptr, bytes, chars}` for `text`, and `{ptr, bytes}` for `binary`. The payload
  bytes stay shared with the origin. This is what makes `xs.elements`, `xs[i]`
  bounds checking, `write xs`, and `.bytes`/`.chars` work through the reference
  without copying the data.
- **Storage targets (scalars, `pointer`, structs, enums, optionals, lexicons)**
  — the reference holds the address of the origin's storage slot. Reassignment
  by the owner is visible through the reference, and writes through the
  reference update the same slot.

The reference also participates in the ownership model: `ref of ref of T` and
`ref of view of T` are rejected, a single struct field may hold a reference, and
arrays and lexicons cannot contain references. These restrictions keep value
semantics predictable for collections.

#### `readonly` Is a Capability

`readonly ref of T` denies every write through the holder: `value at r = v`,
element and field writes, `grow`, `shrink`, and lexicon insertion or removal
are compile errors. It describes the permission the holder does not have; the
owner or another writable reference may still change the data. A writable
reference may be passed where a `readonly` reference is expected, never the
reverse.

A raw `pointer` has no equivalent. Anything reachable through a pointer can be
written by any function that is willing to write `unsafe value at p = …`.

#### Freeze and Escape

References are safe to use because the compiler prevents their origin from being
replaced or resized while they are live:

- A **count-carrying reference** freezes its origin for the rest of the
  function: `grow`, `shrink`, and whole-origin reassignment are compile errors
  once a reference to it has been taken. Element writes stay allowed because
  they change the shared buffer, not its address or count.
- A **storage reference** does not freeze its origin, because its slot address
  is stable; the owner's reassignment updates the same slot.
- A reference never escapes the function that creates or receives it: it cannot
  be returned, stored in a global or suite variable, or returned after being
  received as a parameter. The compiler also rejects returning or storing an
  FFI-origin reference.

The raw-pointer escape rule exists too, but it is weaker and deliberately so:
it is per-function and syntactic, does not follow aliases, does not detect a
pointer stored into a struct that later escapes, and does not verify across a
call boundary. Resizing an array through a raw `pointer` is not prevented at
all. This is why references, not pointers, are the normal way to alias.

### What a Raw Pointer Is For

Raw pointers are not second-class citizens — they are the right tool for a
different job:

- **The C boundary** — `import fn` and `export C fn` signatures use `pointer`,
  which maps directly to C's `void*`. A reference has no C representation.
- **Heap memory** — `allocate(size)` returns a `pointer`, and `release ptr`
  frees it; `on exit release` automates the pairing.
- **Pointer arithmetic** — `ptr + u64`, `ptr - u64`, and `ptr - ptr` (byte
  difference) walk raw memory at offsets. References have no arithmetic.
- **Bit reinterpretation** — `pointer to x` followed by
  `unsafe value at p unsafe bitcast` reinterprets the bits of one type as
  another (`f32` → `u32`), with compile-time width checking.
- **Opaque addresses** — an address from C, a hardware register, or an
  allocation has no Lale type until it is dereferenced with a chosen type.

Data pointers stay raw by design (`ARCHITECTURE.md` §5.14); the one planned
exception is the typed `fn (...)` code pointer, which is not a data pointer.

### Why Pointers Cannot Replace References as Function Parameters

Every function parameter in Lale is passed by value, and the parameter's type
says whether it is an owning value or a reference value (LDP-0012). A reference
parameter is declared `x as ref of T` (or `readonly ref of T`), and the caller
writes `ref to x`. That call-site spelling is also the alias-explicitness marker:
it tells the reader that the callee may reach the caller's storage.

Replacing reference parameters with `pointer` parameters fails for each category
of target type in a different way:

#### 1. Scalar Mutation

A scalar mutation is the case a pointer can almost cover:

```lale
fn bump(x as ref of i32) returns nothing     // caller: bump(ref to n)
    var current as i32 = value at x
    value at x = current + 1 as i32
end fn
```

With a pointer, `fn bump(p as pointer)` plus `unsafe value at p = …` still
changes the caller's variable, but loses three things:

- **Type agreement** — the callee's write type is chosen by the callee's
  context, not checked against the caller's variable type. The compiler tracks
  the pointed-to type internally (`pointer_to_type`), but that tracking is
  intraprocedural and does not verify a call boundary.
- **`readonly`** — there is no read-only pointer form to reject an accidental
  write.
- **A safe spelling** — every read and write becomes an `unsafe` operation.

#### 2. Arrays, `text`, and `binary` — the Critical Gap

The length and shape of a count-carrying value live in its descriptor. A
`ref of array of i32` parameter carries that descriptor copy, so the callee can
use `xs.elements`, bounds-checked `xs[i]`, and `write xs`, and `readonly ref`
prevents writes — all with no copy of the payload and no `unsafe`.

A raw `pointer` argument carries only an address. To pass an array through a
pointer you must pass the count separately and reconstruct every access by hand:

```lale
fn total(p as pointer, count as u64) returns i32
    var sum as i32 = 0 as i32
    var i as u64 = 0 as u64
    loop when i < count
        var element as pointer = p + (i * 4 as u64)   // stride must be known by hand
        var value as i32 = unsafe value at element    // type from context; no bounds check
        sum = sum + value
        i = i + 1 as u64
    end loop
    return sum
end fn
```

What disappears in that translation:

- the length and bounds checking (`xs.elements`, `xs[i]` bounds check);
- the element type and stride, which the programmer must hard-code (4 bytes for
  `i32`) — a wrong stride silently reads garbage;
- the descriptor operations (`write xs`, `.bytes`, `.chars`, `size of`);
- the `readonly` guarantee;
- the literal exception that lets a pure `text`/`binary` literal be passed where
  a `readonly ref` is expected, because the literal has static storage.

The stdlib shows the real shape of this loss: `parse_float(input as readonly ref
of text)` reads `input.chars`, `input.bytes`, and `input.bytes`-based ranges. A
pointer-only signature would need a `(pointer, length)` pair and unsafe byte
reads at every access.

#### 3. Structs, Enums, and Optionals

A storage reference supports typed projections as lvalues:

```lale
fn move_right(p as ref of Point) returns nothing
    p.x = p.x + 1.0
end fn
```

A raw pointer cannot project a field. The caller would have to take
`pointer to point.x` (or compute the field offset by hand), and an optional
write through `value at r = v` — which follows the ordinary optional wrap rule —
would become a raw slot write with no knowledge of the optional's layout.

#### 4. Lexicons

A writable `ref of lexicon of text to T` supports the lexicon key operations —
`key in r = v`, `remove key from r`, `r.elements`, and traversal — on the
origin, including internal buffer reallocation. None of this is expressible
through an opaque `pointer` without exposing the lexicon's internal descriptor
layout.

#### 5. Other Producers of References

References are not only created by `ref to x`. Reading an `inline` array field
of a struct and binding an FFI `ref` / `readonly ref` return both **produce** a
reference value (LDP-0013 §3.2.2, §3.3.2). Removing the reference type would
leave those results with no type to land in.

### Why References Cannot Replace Pointers

References are deliberately restricted so they stay safe: no arithmetic, no
null, no arbitrary address, no C representation, no bit reinterpretation, and no
forgetting that an origin exists. The C boundary requires `void*`-compatible
addresses; `allocate`/`release` and hardware addresses are raw by nature; and
reinterpreting bits is the explicit `unsafe bitcast` path. Those are exactly the
jobs Lale gives to `pointer`. Removing `pointer` would remove FFI, manual
memory, pointer arithmetic, and bit reinterpretation.

### The "One Concept" Alternatives, Examined

| Alternative                              | What happens                                                                                                                                                                                                                                                             | Verdict                                         |
| ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------- |
| **Keep `pointer` only**                  | Ordinary aliasing becomes untyped and `unsafe`; array, `text`, `binary`, optional, and lexicon parameters lose length, bounds, `readonly`, and freeze; stdlib signatures degrade to `(pointer, count)` pairs; `inline` field reads and FFI `ref` returns lose their type | Cannot cover references; makes safe code unsafe |
| **Keep `ref of T` only**                 | Loses FFI, `allocate`/`release`, pointer arithmetic, and `unsafe bitcast`; references have no C representation                                                                                                                                                           | Cannot cover pointers                           |
| **Typed pointers `pointer to T`**        | A typed pointer is a reference. It reintroduces the structural typing and lifetime questions that made raw pointers the design in `ARCHITECTURE.md` §5.14; a raw form is still needed for FFI and arithmetic, so the concept count does not drop                         | Same two concepts with different spellings      |
| **One unified type with an unsafe mode** | The endpoint is two modes of one type — typed/safe and raw/`unsafe` — with a large migration cost                                                                                                                                                                        | Same two mental models, new syntax              |

The count of concepts does not fall in any of these options: at best, the two
roles are given one name and two spellings, at the cost of a language rewrite.

### The Cost of Keeping Both

The overlap is real, and it is worth being honest about the price:

- Learners must learn two non-owning forms, two creation spellings (`pointer to`
  and `ref to`), and two dereference spellings (`unsafe value at p` and
  `value at r`).
- The escape rules are asymmetric: references have type-aware per-function
  checks, while pointer escape checking is syntactic and has documented gaps.
- The compiler carries both `IrType::Reference` and `IrType::Ptr`, plus internal
  pointed-to-type tracking — a second exception to "raw pointers only"
  alongside the planned function pointer.

Those costs buy a safe, typed, length-carrying aliasing form without garbage
collection or lifetime annotations, and a raw systems layer that stays
compatible with C. Closing the gaps that remain — sharper documentation and
stronger pointer escape checking — reduces the mental load without removing
either capability.

### Rule of Thumb

| You want to…                                                                           | Use                                               |
| -------------------------------------------------------------------------------------- | ------------------------------------------------- |
| Let a function change the caller's variable, field, or element                         | `ref of T`, caller writes `ref to x`              |
| Pass a large value without copying, read-only                                          | `readonly ref of T`, caller writes `ref to x`     |
| Read an array, `text`, or `binary` through a parameter with length and bounds checking | `readonly ref of T`                               |
| Mutate array elements, `text` bytes, or a lexicon through a parameter                  | `ref of T`                                        |
| Give a function an opaque address to pass to C                                         | `pointer`                                         |
| Manage heap memory                                                                     | `pointer` with `allocate` / `release`             |
| Walk memory at byte offsets                                                            | `pointer` with pointer arithmetic                 |
| Reinterpret bits                                                                       | `pointer to` + `unsafe value at … unsafe bitcast` |

A related non-owning form is the ranged **view** (`view of T`, `xs[a to b]`),
deferred to 2.0.0. It is a third concept, not a synonym for either: a view
follows the origin's descriptor so it survives growth, while a count-carrying
reference holds a descriptor copy and freezes the origin. That distinction is
covered in `LDP-0013` §3.5.

### Further Reading

- [lale.md](lale.md) — References, Pointers, and Parameter Passing
- [terminology.md](terminology.md) — reference values, origins, and aliases
- [LDP-0012](proposals/LDP-0012-parameter-passing-and-alias-explicitness.md) —
  parameter passing, `ref` values, and alias explicitness
- [LDP-0013](proposals/LDP-0013-dynamic-arrays-views-and-general-references.md) —
  reference representations, operations, freeze, and escape
- [ARCHITECTURE.md](ARCHITECTURE.md) — §5.14 Raw Pointers Only and §5.14d
  Function Parameter Passing
