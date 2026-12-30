<img src="lale-logo.jpg" align="right" alt="Lale logo" width="200">

# Lale User Guide

**Website**: [lale-lang.dev](https://lale-lang.dev)

## Overview

**A natural, expressive systems language for technical and reliable software.**

Lale is an open-source programming language designed for people who build things. It aims to make software **easy to learn, easy to read, and easy to maintain** — without giving up the performance, safety, and control expected from a systems language.

> **Terminology:** Terms in this guide follow the [Lale Terminology](terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the lower-level terms used here and in the design records — variable, binding, storage slot, descriptor, reference, origin, receiver, copy, and move — read it. The terminology guide is non-normative for language rules; this guide and the LDPs remain authoritative.

Lale is especially designed for **engineering, science, mathematics, and other software where the code itself should express the ideas behind the program.** It brings together features rarely found in one language:

- **Physical units**: The compiler checks your units, so `inch + cm` is caught as an error — no more imperial/metric mix-ups
- **Math-friendly syntax**: Greek letters (`α`, `β`) and subscript digits (`x₁`, `x₂`) work as variable names — your code matches the formulas
- **No hidden conversions**: Every type change is visible in your code — no surprises
- **1-based arrays**: Arrays start at index 1, matching mathematical convention

### Built‑in, not bolted‑on

Lale takes a deliberate stance: features that make code safer or more readable belong in the language itself, not in a library you have to import.

```lale
// Optional types — no import needed, no method calls
fn show(input as text) returns nothing
    var result as f64? = parse_float(ref to input)
    if result has value          // reads like English
        var m as f64 = value of result
    else
        alert "invalid input"    // red "Alert" prefix, to stderr
    end if
end fn

// Error stack — collect diagnostics without ceremony
add error "config file not found"
if errors has messages
    alert error messages      // print all at once
end if
```

Other languages implement `Option<T>`, `Result<T,E>`, logging, and error formatting as standard‑library types and functions. Lale bakes them into the grammar. Why?

- **Flatter learning curve.** `if val has value` is English. `if val.is_some()` requires knowing a method name.
- **Compile‑time safety.** The compiler knows about `T?` and can warn when you forget to check it. A library type can't.
- **Zero boilerplate.** No `use std::option` or `import logging`. The tools you use every day are always there.

The test for what becomes grammar vs. stays in the standard library is simple: _does the compiler need to know about it to keep you safe or make the code read naturally?_ If yes, it's language. If it's just data transformation (like parsing JSON), it's library.

## UTF-8 Everywhere: Full Unicode Support

Lale is designed with **UTF-8 as a first-class citizen throughout the compiler pipeline**—from parsing to code generation. This enables scientific computing code to naturally express mathematical concepts directly in source.

### Unicode Identifiers

Identifiers can include:

- **Latin letters** with diacritics: `café`, `naïve`, `résistance`
- **Latin-1 extended** characters: `À`, `é`, `ñ`, `ü`
- **Greek and Coptic letters**: `α`, `β`, `Δx`, `μ`, `σ`, `θ`
- **Cyrillic letters** (Russian, Ukrainian, Serbian, Bulgarian): `Д`, `о`, `л`, `ж`
- **CJK scripts** (Chinese, Japanese, Korean): `中`, `あ`, `한`, and 20,000+ ideographs
- **Hangul** (Korean): `ㄱ`, `ㄴ`, `ㄷ` (Jamo and syllables)
- **Indic scripts** (Devanagari, Bengali, Tamil, Telugu, Kannada, Malayalam, etc.)
- **Arabic and Hebrew**: `ع`, `ש`, `ר`
- **Thai, Lao, Tibetan, Myanmar** and other Southeast Asian scripts
- **Subscript digits**: `x₁`, `y₂`, `z₃` — **a rare feature** that allows variable names to directly mirror mathematical notation
- **Combining diacritical marks**: Combining marks that modify base characters (U+0300-U+036F, U+1AB0-U+1AFF, U+1DC0-U+1DFF, U+20D7)

Lale has **no reserved keywords** — words like `var`, `fn`, `type`, `if`, `loop`, and `return` are valid identifiers. The grammar uses PEG ordered choice to distinguish statement keywords from identifiers: `type()` is a function call, `type Point … end type` is a type definition. The one exception is the built-in constant `π`, which is reserved (see [The Constant π](#the-constant-π)).

Because there are no reserved keywords, statement-starting words are **soft-reserved at the start of a statement**. The grammar matches statement forms first, so a line beginning with `write`, `alert`, `debug`, `loop`, `when`, or `type` is parsed as that statement whenever the keyword form matches — `write x` is output, not a call to a variable named `write`. The same words remain ordinary identifiers everywhere else (`var write as i32 = 1`, `type()`, function parameters, field names), and `write()` still parses as a function call because the output statement requires a space after `write`. Avoid using a statement-starting word as a value or function call at the very start of a statement.

### Subscript Digits: A Unique Feature

Most programming languages forbid subscript digits in identifiers. Lale allows them, enabling code that reads like mathematics:

```lale
// Mathematical notation directly in code
var x₁ as f64 = 2.5
var x₂ as f64 = 3.7
var Δx as f64 = x₂ - x₁
write "Δx = {Δx}"

// Compatible with Greek letters for physical quantities
var α₁ as f64 = 0.5
var α₂ as f64 = 1.5
write "α₁ = {α₁}, α₂ = {α₂}"
```

> **A subscript digit is not a digit.** `x₂` (subscript two) and `x2` (the ASCII
> digit two) are **different identifiers**. They look almost identical in many
> fonts, but they name different variables:
>
> ```lale
> var x₂ as f64 = 2.5     // subscript two
> var x2 as f64 = 3.5     // ASCII two — a different variable
> write x₂ + x2           // 6.0
> ```
>
> Choose one spelling convention per codebase and stick to it — do not mix `x₂`
> and `x2` for the same quantity.

#### Why This Matters for Scientific Computing

Mathematical papers use subscripts extensively. Lale allows your code to match the notation directly, reducing the cognitive gap between the paper and the implementation. This is especially valuable when:

- Converting algorithms from research publications
- Working with indexed parameters (x₁, x₂, ... xₙ)
- Implementing physics formulas with multiple unknowns
- Building numerical methods with sequential approximations

#### Superscript Digits

Superscript digits are also supported — not as identifier characters, but as a concise power-operator syntax in expressions:

```lale
var m as f64 = 2.0
var v as f64 = 5.0
var E as f64 = 0
E = 0.5⋅m⋅v²    // v² = v ^ 2, ⋅ = scalar multiply
write "Kinetic energy: {E} J"
```

Unlike subscript digits (which extend identifiers: `x₁` is a variable named `x₁`), superscript digits are operators: `v²` means `v ^ 2`, `x⁻¹` means `x ^ (-1)`, and `x²³` means `x ^ 23`. Only the ten superscript digits (`⁰¹²³⁴⁵⁶⁷⁸⁹`) and the superscript signs (`⁺⁻`) are recognized — other Unicode superscript characters (parentheses `⁽⁾`, letters `ᵃᵇ`, etc.) are not valid operators.

For scalar multiplication, the dot operator `⋅` is equivalent to `*` — use whichever makes your formulas more readable. Spaces around operators are optional. Combined with superscript powers, a formula like `0.5⋅m⋅v²` transcribes directly from a physics textbook.

## Installation

Lale requires a two-step build process: the compiler must be built first, then the standard library archive. Use the automated full build for simplicity.

### Quick Installation (All Platforms)

```bash
# Clone the repository
git clone <lale-repo-url>
cd lale

# Full release build (compiler + standard library)
cargo make build-full-release

# Install compiler and standard library to /usr/local/bin (Unix-like systems)
cp target/release/lale /usr/local/bin/
cp target/release/std.a /usr/local/bin/

# Verify installation
lale --version
```

### Windows Installation

```bash
# Clone the repository
git clone <lale-repo-url>
cd lale

# Full release build (compiler + standard library)
cargo make build-full-release

# Create user bin directory
mkdir %USERPROFILE%\bin

# Copy executable and standard library
copy target\release\lale.exe %USERPROFILE%\bin\
copy target\release\std.a %USERPROFILE%\bin\
```

## CLI Options

### Standard Library Level Selection

Lale supports standard library level selection to control which standard library modules are compiled in:

```bash
# No standard library (only built-in compiler functions)
lale run program.lale --stdlib-level=none

# Core standard library (core.lale, no file I/O)
lale run program.lale --stdlib-level=core

# Full standard library (default)
lale run program.lale
lale run program.lale --stdlib-level=full
```

All commands support standard library level selection:

```bash
lale run program.lale --stdlib-level=none
lale run program.lale --stdlib-level=core
lale run program.lale --stdlib-level=full
```

### Release Mode

```bash
# Debug mode (default) — `#debug` is true, full error diagnostics
lale run program.lale

# Release mode — `#debug` is false, optimised output
lale run program.lale --release
```

The `--release` flag sets the `#debug` compile-time constant to `false`, which can be used with `#if` for conditional compilation of debug-only code. In release mode, `assert` and `debug` statements are not compiled, and error messages are more concise (no source location details).

### Exit Path Analysis

The compiler can statically trace every code location that can cause the program to
terminate or abort at runtime. This helps audit mission-critical and daemon applications:

```bash
# Show all exit paths (debug mode — includes asserts and debug output)
lale run program.lale --show-exit-paths

# Show exit paths in release mode (excludes asserts and debug, since they are not compiled)
lale run program.lale --show-exit-paths --release
```

#### Reported Exit Sources

| Source          | Example          | When it exits                   |
| --------------- | ---------------- | ------------------------------- |
| `exit program`  | `exit program 1` | Always (explicit)               |
| `assert`        | `assert x > 0`   | Condition is false (debug only) |
| `value of`      | `value of opt`   | Optional is Nothing             |
| Transitive call | `validate(x)`    | Callee has an exit path         |

> **Note:** "Transitive call" means any call to a user-defined function whose
> body (directly or transitively) reaches one of the sources above. The example
> `validate(x)` is a placeholder for such a function — Lale has no built-in
> `validate`.

#### What This Feature Is NOT

> ⚠️ The exit-path report identifies every **definite** exit site in the code —
> places where the compiler can syntactically determine that the program may
> terminate. It is **not a proof** that the program cannot crash. The following
> are NOT detected:
>
> - Array index out-of-bounds at runtime
> - Unsafe raw-pointer dereferences (`unsafe value at`)
> - Null-pointer accesses through FFI
> - Division by zero
> - Stack overflow or out-of-memory conditions
>
> For those, treat this report as an audit aid, not a safety guarantee. A clean
> report means none of the **detected** exit categories were found — it does
> not mean the program is crash-free.

#### How It Works

The compiler walks the AST and records every **direct** exit site (Tier 1):

- `exit program <code>` — always explicit.
- `assert <condition>` — recorded only in debug mode, because asserts are not compiled in release builds.
- `value of <optional>` — recorded where the optional could be `Nothing`.

It then builds a call graph over user-defined functions and propagates exit
reachability from callees to callers (Tier 2). Any call site of a function whose
body reaches an exit — directly or transitively — is reported as a transitive
exit source. The propagation is cycle-safe and only considers calls between
user-defined functions.

### Manual Two-Step Build (Advanced)

If you prefer more control, you can build each step manually:

#### Step 1: Build the Compiler

```bash
cargo build --release              # Release mode
# or: cargo build                  # Debug mode
```

#### Step 2: Build the Standard Library

```bash
cargo make build-stdlib-release      # Release mode
# or: cargo make build-stdlib-debug  # Debug mode
```

Both steps must use the same build mode (both release or both debug).

## Getting Started

### Your First Program

```lale
write "Hello, World!"
```

Save this as `hello.lale` and run it:

```bash
lale run hello.lale
```

`write`, `warn`, `read`, and `debug` are language statements (keywords) — they are always available without any import. The standard library provides additional functions like file I/O, math functions, and type conversion helpers.

### Running the Compiler

Running a Lale program means _compiling_ it — turning source text into a form the computer can execute. Along the way the compiler builds two intermediate forms: the _abstract syntax tree (AST)_, a tree-shaped representation of your program's meaning, and the _intermediate representation (IR)_, a lower-level form closer to machine instructions. `lale run` executes the IR with the _interpreter_, which runs the program step by step in software rather than producing a standalone native executable.

```bash
# Compile and execute using the interpreter
lale run examples/complex.lale

# Display the parsed AST (for debugging)
lale run examples/complex.lale --print-ast

# Display the intermediate representation (IR)
lale run examples/complex.lale --print-ir
```

**Planned (future):** Native code compilation via `lale build` and `lale exec` will be implemented once the interpreter is complete (see [ARCHITECTURE.md § 2](ARCHITECTURE.md#2-execution-model-and-backend-strategy)).

## Read source from stdin

```bash
echo 'write "hello"' | lale run -
```

### Build Optimization

**Planned (future):** Native code compilation (`lale build` and `lale exec`) will use **O0 (no optimization)** by default initially, with a `--optimize [LEVEL]` flag to control optimization levels (0-3). O3 will become the default for production builds.

### Reading from stdin

Use `-` as the source file to pipe Lale source code through standard input
(not to be confused with the `read` statement which reads data during execution):

```bash
# Simple one-liner (code via stdin)
echo 'write "hello"' | lale run -

# Multi-line input
cat <<EOF | lale run -
var x as i32 = 42
write "Value: {x}"
EOF

# Pipe a file through stdin
cat program.lale | lale run -
```

When reading source code from stdin:

- Errors display `<stdin>` as the file name
- Module imports (`use` statements) resolve relative to the current working directory

To read data during program execution, use the `read` statement (see [I/O Statements](#io-statements))

### Compilation Modes

Lale currently offers one compilation mode, with more planned for the future:

| Mode              | Command                    | Engine  | Startup   | Runtime Speed      | Use Case                    |
| ----------------- | -------------------------- | ------- | --------- | ------------------ | --------------------------- |
| **Interpreter**   | `lale run file.lale`       | Rust IR | 50-100ms* | Slower (interpret) | Development & portability   |
| **Test**          | `lale test file.lale`      | Rust IR | 50-100ms* | Slower (interpret) | Run in-language test suites |
| **stdin**         | `echo '...' \| lale run -` | Rust IR | 50-100ms* | Slower (interpret) | Quick scripts               |
| **AOT build**\*   | `lale build file.lale`     | Native  | —         | ✅ Native speed    | Distribution (planned)      |
| **AOT execute**\* | `lale exec file.lale`      | Native  | —         | ✅ Native speed    | Performance (planned)       |

\*Planned for a future phase — not yet available.

> **Note:** AOT (ahead-of-time) build and execute modes are **planned for a future phase**. They will be implemented once the interpreter is complete (see [ARCHITECTURE.md § 2](ARCHITECTURE.md#2-execution-model-and-backend-strategy)).

#### Interpreter Mode (`lale run`)

The interpreter is a pure Rust implementation that:

- **Parses** source code to AST
- **Generates** IR (intermediate representation)
- **Executes** instructions directly in software
- **Compiles the standard library on-demand** from `stdlib/src/full.lale` and merges it into your module
- **Requires no external dependencies** — runs on any platform where Rust compiles
- **Supports all language features** including F16, physical units, and Unicode identifiers
- **Trade-off**: ~50-100ms startup overhead for standard library compilation

##### Portability Advantage

Since it's pure Rust, `lale run` works on **any platform where Rust compiles**, without requiring native compilation toolchains, C compiler, or external libraries. This makes it ideal for cross-platform scripts and embedded use cases.

#### Native Code Compilation (`lale exec` and `lale build`) — Planned

Ahead-of-time (AOT) compilation will produce native machine code:

- **Generates** IR from AST
- **Compiles to optimized IR** and produces native machine code
- **Links the standard library** from a pre-compiled archive file (`std.a`)
- **Produces platform-specific binaries** (x86-64, ARM, etc.)
- **Applies full compiler optimizations** (O3 in production builds)
- **No runtime interpretation** — direct execution at native speed
- **Trade-off**: Requires native compilation toolchain and produces binaries specific to the target platform

#### F16 (Half-Precision Float) Support

The `f16` type is carried internally as `f64` in the interpreter, so there is no true half-precision rounding yet. Native half-precision support is planned for a future phase.

---

## Standard Library

### Importing the Standard Library

Use `use all from std.full` to import all standard library symbols, or specify particular symbols:

```lale
use abs from std.full    // Import specific functions from std
use all from std.full    // Import all standard library symbols
```

The standard library provides core functionality including absolute value operations and C library bindings. See **[stdlib.md](stdlib.md)** for complete documentation.

### How the Standard Library Works

The standard library works differently in each compilation mode:

#### For `lale run` (Interpreter)

- **Source code approach**: When you `use all from std.full`, the compiler loads and compiles `stdlib/src/full.lale` to IR on-demand
- **Runtime merging**: The compiled stdlib IR is merged into your module's IR before execution
- **Pure interpreter**: No external binaries needed—the interpreter directly executes the merged IR
- **Startup cost**: ~50-100ms for standard library compilation on first run
- **Portability**: Works on any platform where Rust compiles (no native toolchain required)

#### Planned for Native Code Compilation (`lale exec` and `lale build`)

- **Binary linking**: The standard library will be pre-compiled to an archive file (`std.a`)
- **Automatic size optimization**: Only the functions your program actually uses are included in the final binary
- **No runtime compilation**: Pre-compiled binary linked into the final executable
- **Performance**: Full compiler optimizations applied during standard library build
- **Distribution**: A single, self-contained binary with no dependencies

#### Standard Library Build Process

##### Current (Interpreter)

The standard library source (`stdlib/src/`) is compiled on-demand at runtime.

**Planned (future):** When native code compilation is implemented:

1. The compiler itself is built first (just like now)
2. The compiler then compiles `stdlib/src/full.lale` to a pre-compiled library file
3. Both the compiler and the library are placed in the same directory
4. When running `lale exec` or `lale build`, the linker finds `std.a` automatically

### Standard Library Modules

The standard library is organized into focused modules:

- **Core**: `parse_float()`, `parse_int()`, `parse_uint()`, `__lale_malloc()`, `__lale_read_uptime()` — String parsing, memory management, and boot-relative time
- **Full**: `abs()`, `absf()` — Mathematical operations
- **File I/O**: `openFile()`, `readFile()`, `writeFile()`, `closeFile()`, `seekFile()` — one platform-neutral facade (`std.file_io`) over POSIX, WASI, and Windows implementations
- **Runtime Support**: Customizable system functions (user-replaceable, see §4.8 of ARCHITECTURE.md)

Module symbols must be imported before use. For example, `use all from std.core` brings `parse_float`, `parse_int`, and `parse_uint` into scope; they are not implicitly available.

For detailed documentation on all available functions, see **[stdlib.md](stdlib.md)**.

### Boot-Relative Time

`__lale_read_uptime()` returns the elapsed time since boot as a `u64 in <ns>` (nanoseconds). It is **monotonic** (readings never decrease within a boot) and **includes suspend time** (time asleep counts). There is no new time type — the `<ns>` unit is checked like any other unit.

Measure an interval by guarding the subtraction:

```lale
var t0 as u64 in <ns> = 0
t0 = __lale_read_uptime()
do_work()
var t1 as u64 in <ns> = 0
t1 = __lale_read_uptime()
when t1 >= t0
    var dt as u64 in <ns> = 0
    dt = t1 - t0  // elapsed time
end when
```

Or set a deadline with addition:

```lale
var started as u64 in <ns> = 0
started = __lale_read_uptime()

loop
    when __lale_read_uptime() >= started + 1000000000 <ns>  // 1 s elapsed
        exit loop
    end when
    do_step()
end loop
```

Wall-clock time (calendars, zones, leap seconds) is a separate, library-level concern; `__lale_read_uptime()` only measures elapsed time.

### Custom Entry Points (No Standard Library)

Use the `--stdlib-level=none` flag to disable standard library:

```bash
lale run program.lale --stdlib-level=none
```

This allows you to provide your own implementations of runtime functions and entry point logic.

### Extending the Standard Library (Future)

Full module search paths and custom library locations will be supported via `$LALE_PATH` environment variable in a future phase.

---

## Language Reference

### Statement Separation

Lale separates statements with line breaks, and treats a semicolon **exactly**
the same as a new line. Use either — or both — without changing the meaning:

```lale
var a as u32 = 1
var b as u32 = 2; var c as u32 = 3   // semicolon and new line are interchangeable
var d as u32 = a + b + c
```

Semicolons are optional in most programs but always valid. There is no ambiguity
as in JavaScript, where a missing semicolon can silently change what a statement
means; in Lale a semicolon and a line feed are the same token, so the choice is
purely one of style.

### Variable Definitions

Use `var` to define and initialize a variable:

```lale
var x as u8 = 5
var name as text = "Alice"
var active as bool = true
```

Lale has **no default numeric type** — unlike C (`int`), Rust (`i32`), or Python (`int`). When `var` has no `as type` annotation, the type is inferred from the right-hand side expression. A bare literal like `42` has no type of its own, so `var x = 42` is a compile error (no type to infer from). The programmer must provide context: `var x as u8 = 42`, `var x = 42 as i32`, or `var x = someExpression` where `someExpression` has a known type. Optional variables are declared with the `?` modifier (`var v as f64? = nothing`) and values are auto-wrapped: `var v as f64? = 42 as f64` produces a present optional.

At module scope, the initializer must also be a compile-time constant; see
[Global Variable Initializers](#global-variable-initializers).

#### Variables Inside Loops

You can define a `var` inside a loop body — its value can change each iteration. There is no performance penalty: the memory for the variable is reserved once, not re-allocated on every pass. This is the same as in C, C++, Rust, Go, and Zig.

Some statements **auto-define** variables without an explicit `var` declaration — the
type is implied by the statement. These work like `var` but with no declaration needed:

| Statement                | Auto-defined variable | Type   |
| ------------------------ | --------------------- | ------ |
| `loop var i as u32 ...`  | `i`                   | `u32`  |
| `read userInput as text` | `userInput`           | `text` |

Use `unsafe decl` to declare a variable without initialization (unsafe):

```lale
unsafe decl x as i32
```

An array `unsafe decl` states its count in an extent clause
(`unsafe decl buffer as array of u8 of 1024 elements`). It is function-local:
at module scope an array `unsafe decl` must have a zero-product shape, because
module-level storage is static data and a nonzero payload would need allocation
when the program loads. The element type must be **cleanup-free**: `array`,
`text`, `binary`, optionals, and structs or enums containing any of them are
rejected, because the destructor would follow uninitialised bytes. A fill clause
cannot be combined with `unsafe decl` — `unsafe decl b as array of i32 of 1000
elements filled with 0` is a compile error.

A lexicon cannot be declared with `unsafe decl`: an uninitialised lexicon would
be an owning container with uninitialised internals. Declare an empty one with
`{}` instead — `var names as lexicon of text to i64 = {}`.

### Data Types

| Type                      | Description                                                  |
| ------------------------- | ------------------------------------------------------------ |
| `u8`, `u16`, `u32`, `u64` | Unsigned integers                                            |
| `i8`, `i16`, `i32`, `i64` | Signed integers                                              |
| `f16`, `f32`, `f64`       | Floating point                                               |
| `bool`                    | Boolean (`true` / `false`)                                   |
| `char`                    | Single character                                             |
| `text`                    | String (UTF-8, null-terminated)                              |
| `binary`                  | Owned byte buffer (`{ ptr, bytes }`, no null terminator)     |
| `byte`                    | Raw octet (not a number)                                     |
| `pointer`                 | Raw pointer (untyped)                                        |
| `lexicon of text to T`    | Insertion-ordered map from `text` keys to values of type `T` |

#### Numeric Literal Form

A numeric literal must have at least one digit on each side of the decimal
point — Lale prefers explicitness over shorthand. Write `0.5`, not `.5`, and
`5.0`, not `5.`:

```lale
var half as f64 = 0.5     // ✅ explicit
var bad as f64 = .5       // ❌ ERROR: leading dot not allowed

var five as f64 = 5.0     // ✅ explicit
var bad2 as f64 = 5.      // ❌ ERROR: trailing dot not allowed
```

This is the same principle as Lale's rejection of implicit type conversions: a
number should state its magnitude unambiguously. The parser enforces the rule
before semantic analysis, so the error points at the literal itself.

#### The `byte` Type

A `byte` is a raw 8-bit octet, deliberately **not** a number. It has no
arithmetic (`+ - * / %`) and no ordering (`< <= > >=`). It supports bitwise
operations (`bitwise and`, `bitwise or`, `bitwise xor`, `invert`) and equality.
Byte literals are written `0x[NN]` with exactly two hex digits (lowercase,
uppercase, and mixed case are accepted and output is always uppercase). A
plain `0xNN` literal is a number, not a byte:

```lale
var a as byte = 0x[50]
write a            // outputs 50 (two uppercase hex digits, no 0x prefix)

var b as byte = 0x[00]
b = a bitwise and 0x[0F]
var n as u8 = a as u8    // explicit conversion to a number
var c as byte = n as byte // explicit conversion back
```

This matches the C++ `std::byte` philosophy: a `byte` makes no assumptions about
whether its contents are a number, a character, or raw data. To treat it as a
number, convert it explicitly.

#### The `binary` Type

A `binary` is a compiler-managed, owned byte buffer. Its layout is
`{ ptr: pointer, bytes: u64 }` (16 bytes). Unlike `text`, it has **no** code-point
counter and **no** null terminator.

`binary` is the type for reading and writing raw bytes. A raw-bytes literal is
written `0x[...]` with hex digits in byte pairs (input may be lowercase,
uppercase, or mixed; output is always uppercase); spaces and tabs are ignored
for visual grouping. The bytes are laid out in written order and leading zeros
are preserved:

```lale
var header as binary = 0x[01 02 AF]
write header.bytes       // 3

var one as binary = 0x[50]   // one-byte binary in a binary context
```

A single-byte `0x[50]` literal is a `byte` unless the expected type is `binary`
(or a wrapper around it), so `var b as byte = 0x[50]` is a byte and
`var b as binary = 0x[50]` is a one-byte binary. A multi-byte literal is always
`binary`; writing `0x[0102]` in a `byte` context is a type error. The digit count
must be even and the brackets must contain at least one byte.

The literal's bytes live in immutable static storage. `ref to 0x[01 02 AF]`
yields a `readonly ref of binary`, while `ref to 0x[50]` yields a `readonly ref
of byte`.

`binary` is the type for reading and writing raw bytes:

```lale
use openFile, readBytes, writeBytes, closeFile from std.file_io

fn write_and_read_bytes() returns nothing
    // Write four raw bytes to a file.
    var fd as i32? = openFile(ref to "data.bin", ref to "w")
    var f as i32 = value of fd

    var payload as binary = binary(__lale_malloc(4 as u64), 4 as u64)
    unsafe value at payload.ptr = 0x41 as u8
    var p1 as pointer = payload.ptr + 1 as u64
    unsafe value at p1 = 0x42 as u8
    var p2 as pointer = payload.ptr + 2 as u64
    unsafe value at p2 = 0x43 as u8
    var p3 as pointer = payload.ptr + 3 as u64
    unsafe value at p3 = 0x44 as u8

    var written as i64 = writeBytes(f, ref to payload)   // writes 0x41 0x42 0x43 0x44
    var _ as i32 = closeFile(f)

    // Read the raw bytes back.
    var fd2 as i32? = openFile(ref to "data.bin", ref to "r")
    var g as i32 = value of fd2
    var data as binary = readBytes(g, 4 as i64)
    var _ as i32 = closeFile(g)

    write data.bytes   // 4
    var q0 as pointer = data.ptr
    var first as u8 = unsafe value at q0 unsafe bitcast
    write first        // 65
end fn

write_and_read_bytes()
```

Like `text`, a `binary` is owned and managed by the compiler: it is freed at scope
exit, deep-copied when passed by value, and tracked by the leak detector. The only
differences from `text` are the missing code-point counter and the missing null
terminator.

#### Arrays

Arrays in Lale use **1-based indexing**, following mathematical convention. Every
array is a **dynamic array**: the type states the element type (and the rank for
the multidimensional form), while the element count is a runtime value.

```lale
var numbers as array of i32 = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]

// First element is at index 1 (not 0)
write numbers[1]       // outputs 1
write numbers[5]       // outputs 5
write numbers.elements // outputs 10

// Uniform initialization: state the count, then the value
var filled as array of i32 of 5 elements filled with 42
write filled[3]        // outputs 42
```

The word is **array**, not list. A Lale array is homogeneous and stores
contiguous raw values, like Julia's `Array{T,1}` — not Python's `list`, which is
heterogeneous and holds pointers to boxed objects. A rank-1 array is Lale's
vector — there are no dedicated vector types — and `inline array` is
byte-for-byte a C array member.

An **extent clause** may also be written (`array of i32 of 5 elements`). Extents
are values, not part of the type, so `array of i32 of 5 elements` and
`array of i32` are the same type; the initialiser determines the live count.

##### Why 1-Based?

Lale aligns with how scientists and mathematicians think. Sequences in math are indexed from 1, and this reduces off-by-one errors when implementing numerical algorithms from papers. Julia, MATLAB, and Fortran use 1-based indexing for the same reason.

##### Array Initialization

An array literal is a comma-separated list in square brackets; the declaration
supplies the element type.

```lale
var arr as array of i32 = [10, 20, 30, 40, 50]
var matrix as 2D array of f64 = [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0]]
```

A trailing comma after the last element is allowed, as in Rust or Python:

```lale
var arr as array of i32 = [10, 20, 30,]
```

##### Uniform Fill

To build an array whose elements all start with the same value, state the count
in the extent clause and the value after `filled with`. The value is evaluated
once and copied into every slot. When the element type owns memory (`text`,
`binary`, an array, or a struct or enum containing one), each slot receives its
own **deep copy**, so no buffer is shared between elements.

```lale
var zeros as array of i32 of 1000 elements filled with 0   // 1000 zeros
var ones as array of f64 of 100 elements filled with 1     // 100 ones
write zeros[777]
```

The value must have the element type. An enum variant is written by name:

```lale
enum Shape
    Point
    Circle(f64)
end enum

var dots as array of Shape of 10 elements filled with Point
var discs as array of Shape of 3 elements filled with Circle(2)
```

The fill is a **declaration clause, not an expression**: it has no brackets and
cannot be used as a value. To pass a uniformly filled array to a function, bind
it to a variable first.

A **statically** zero extent with `filled with` is a compile error — there is
nothing to fill. A count that is zero only at run time builds the empty array and
does not evaluate the value.

##### Arrays with Physical Units

Add `in <unit>` to the type annotation to give every element a physical dimension:

```lale
var temps as array of f64 in <K> = [273.15, 300.0, 310.5]
var positions as array of f64 of 10 elements filled with 0 in <m>
```

Individual elements carry the array's unit through reads and writes — `temps[1]` has type `f64` in `<K>`.

##### Empty Arrays and Zero Extents

An empty literal is a valid array of any element type:

```lale
var empty as array of i32 = []
write empty.elements       // 0
write size of empty        // 0

// A rectangular array with a zero extent has no elements, but keeps its shape.
var no_rows as 2D array of i32 = []
write no_rows.elements     // 0
```

A zero extent is checked **before** the extents are multiplied, so a shape with
a zero in it never produces a spurious overflow failure — even beside a huge
extent such as `2D array of i64 of 0 by 9223372036854775807 elements`, which is
accepted and stays empty with no allocation. When every extent is nonzero, an
element count or byte size that overflows is a clean runtime failure before any
allocation is attempted.

##### Rectangular and Jagged Arrays

`2D array of T` (and `3D`, …) is one **contiguous** block in row-major order: every
row has the same length, and the value can be passed to C as a plain block.

`array of array of T` is the **jagged** form: a rank-1 array whose elements are
themselves arrays, each with its own count. Use it when rows genuinely differ in
length.

```lale
var grid as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]   // 2 × 3, contiguous
var rows as array of array of i32 = [[1, 2], [3]]       // two rows, ragged
write grid[2][3]    // 6
write rows[2][1]    // 3
```

The two forms are different types, not two spellings of one: the rectangular form
has one buffer and one set of extents; the jagged form has a descriptor per row.

##### Array Operations

A rank-1 array is Lale's **vector** and a rank-2 rectangular array is its
**matrix**; there are no separate vector or matrix types. The arithmetic below
applies to the array itself, **element by element**.

`+`, `-`, `⊘`, and `%` combine two arrays of the same shape:

```lale
var a as array of i32 = [10, 20, 30]
var b as array of i32 = [1, 2, 3]

write a + b           // [11, 22, 33]
write a - b           // [9, 18, 27]
write a ⊘ [2, 2, 2]   // [5, 10, 15]
write a % [7, 7, 7]   // [3, 6, 2]
```

`⊘` is **Hadamard division**: each element of the left array divided by the
matching element of the right array. The glyph is U+2298 CIRCLED DIVISION
SLASH; `÷` (U+00F7) remains a scalar division spelling. It is a separate
operator on purpose. `/` keeps its scalar meaning, and Lale has **no matrix
division**: `a / b` between two arrays is rejected, because a reader of MATLAB
or Julia would take it for a matrix solve, and there is no such operation to
perform. For a square, invertible matrix, compute `inverse` explicitly and
multiply; `*` remains the matrix product. To divide an array by a scalar,
multiply by the reciprocal — `a * (1.0 / 2.0)` — because `/` never pairs an
array with a scalar.

`*` with a **scalar** scales every element; the scalar may be written on either
side:

```lale
write a * 2     // [20, 40, 60]
write 2 * a     // [20, 40, 60]
```

`*` between **two** arrays is _not_ an element-wise product: it is reserved for
matrix multiplication. To combine two vectors, use the dot or cross product
below.

Each element follows the scalar rule for its type. Adding two arrays of `bool`
is therefore an error, and so is negating an array of an unsigned type:

```lale
var flags as array of bool = [true, false]
// write flags + flags     // ❌ no `+` on `bool`
write not flags            // [false, true]

var counts as array of u32 = [1, 2]
// var neg as array of u32 = -counts   // ❌ an unsigned type has no negative values
var numbers as array of i32 = [1, 2]
write -numbers             // [-1, -2]
```

The **shapes must match**, dimension by dimension. When both shapes are known
while compiling, a mismatch is a compile error:

```lale
var m as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]    // 2 × 3
var n as 2D array of i32 = [[1, 2], [3, 4], [5, 6]] // 3 × 2
// var sum as 2D array of i32 = m + n   ❌ identical dimensions required
```

When a count is known only while the program runs — it came from a `grow`, a
function parameter, or a read — the check happens at run time, before any
element is touched. A mismatch stops the program with a clear message instead of
producing a half-built result.

The **dot product** multiplies matching elements and adds the results, turning
two equal-length vectors into one number:

```lale
var a as array of i32 = [1, 2, 3]
var b as array of i32 = [4, 5, 6]

write a dot b    // 32 — 1·4 + 2·5 + 3·6
write a ⋅ b      // 32 — the same operator written with the dot glyph
```

Both operands must have the same element count and the same numeric element
type. Two empty vectors are valid: a sum of no terms is `0`. The units multiply,
so a dot product of an `<m>` vector and an `<s>` vector is an `<m*s>` number.

The **cross product** is defined for exactly three elements and produces a new
three-element vector:

```lale
var x as array of i32 = [1, 0, 0]
var y as array of i32 = [0, 1, 0]

write x cross y  // [0, 0, 1]
write x ⨯ y      // [0, 0, 1] — the same operator written with the cross glyph
```

A length other than three is an error: rejected while compiling when the length
is known, and by a runtime check otherwise. The element type must be numeric and
the same on both sides, and the result's unit is the product of the operands'
units.

Multiplying two **matrices** uses `*`. A matrix with `m` rows and `n` columns
times a matrix with `n` rows and `p` columns gives a matrix with `m` rows and
`p` columns:

```lale
var a as 2D array of i32 = [[1, 2], [3, 4]]
var b as 2D array of i32 = [[5, 6], [7, 8]]
write a * b        // [[19, 22], [43, 50]]

var row as 2D array of i32 = [[1, 2, 3]]      // 1 × 3
var column as 2D array of i32 = [[1], [2], [3]] // 3 × 1
write row * column                            // [[14]]
```

The inner extents must agree — the left matrix's column count equals the right
matrix's row count — and the check runs before anything is multiplied. A **zero**
inner extent is valid and gives a matrix of zeros, because a sum of no products
is zero.

A matrix can also multiply a **vector**. The vector's length must equal the
matrix's column count, and the result has one element per matrix row:

```lale
var m as 2D array of i32 = [[1, 2], [3, 4]]
write m * [5, 6]     // [17, 39]
```

A vector on the **left** is rejected: Lale has no implicit row-vector meaning,
so `v * m` and `v * w` are compile errors. Write `transpose(m) * v` if that is
what you mean.

`transpose(m)` turns rows into columns. The source is unchanged and the result
is a new matrix:

```lale
var n as 2D array of i32 = [[1, 2, 3], [4, 5, 6]]   // 2 × 3
write transpose(n)                // [[1, 4], [2, 5], [3, 6]]
write transpose(n).dimensions     // [3, 2]
```

`transpose` takes a 2D array _value_, so bind a bare literal to a variable
first. The element type and unit are unchanged; an element that owns memory,
such as `text`, is copied so that source and result never share it.

`determinant(m)` turns a **square** matrix into one number, and `inverse(m)`
produces the matrix that undoes its multiplication:

```lale
var m as 2D array of f64 = [[1.0, 2.0], [3.0, 4.0]]
write determinant(m)                       // -2

var undoing as 2D array of f64? = nothing
undoing = inverse(m)
when undoing has value
    write value of undoing                 // [[-2, 1], [1.5, -0.5]]
    write m * (value of undoing)           // [[1, 0], [0, 1]] — up to rounding
end when
```

Both take a square matrix whose elements are floating-point numbers (`f16`,
`f32`, or `f64`); an integer matrix must be declared with a floating-point
element type, because Lale never converts numbers implicitly. A shape that is
known while compiling to be non-square is a compile error, and a shape that
becomes known only while running is checked before anything is read.

`inverse` returns an **optional** because not every matrix can be inverted. A
matrix is _singular_ when its rows are not independent — then it is `nothing`.
The test is exact: elimination must reach an exactly zero number to divide by.
So a matrix whose elements are tiny but non-zero is still inverted, even when
its determinant rounds to `0`; there is no tolerance that would reject a
nearly singular matrix by mistake. Very large values behave by the ordinary
floating-point rules: an infinity or a NaN in the input gives infinities or
NaNs in the output instead of stopping the program.

The empty `0 × 0` matrix is square too: its determinant is `1` (the product of
no numbers) and its inverse is an empty matrix rather than `nothing`.

The determinant of a matrix whose elements carry a unit is that unit raised to
the number of rows: a `3 × 3` matrix of `<K>` gives a `<K³>` number, and the
inverse carries the reciprocal unit. Because a unit raised to a count that is
only known while running is not a fixed unit, a unit-bearing matrix with a
runtime shape is rejected — make the elements dimensionless, or state the
extent while compiling.

Arrays compare **deeply**. `==` first compares the shape, then the elements
with their own `==`; `!=` is the opposite:

```lale
var same as array of i32 = [10, 20, 30]
write a == same      // true
write a == b         // false
write a != b         // true

var words as array of text = ["ab", "cd"]
write words == ["ab", "cd"]   // true — `text` compares by content
```

The physical unit follows the scalar rule too: `+` and `-` need the same unit
and keep it, `/` divides the units, and a scalar factor multiplies them.

A whole-array compound assignment (`a += b`) is not defined; write the
operation out (`a = a + b`) or update the elements one at a time.

##### Array Bounds Checking

All array accesses are **automatically checked at runtime** to prevent out-of-bounds access. If you attempt to access an invalid index, the program terminates with a clear error message:

```lale
var arr as array of i32 = [10, 20, 30, 40, 50]

write arr[3]       // ✅ OK (valid index in range [1, 5])
write arr[6]       // ❌ Runtime error: index out of bounds
```

##### Error Message Format

```text
ERROR at program.lale:3:10: array index out of bounds (index=6, elements=5)
```

The error shows:

- **File and location** where the invalid access occurred
- **Index value** that was attempted
- **Live element count** that was exceeded

##### Multiple Dimensions

Each dimension is checked against its own live count. A failed check reports
the whole index list and every extent of the array:

```lale
var matrix as 2D array of i32 = [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12]]

write matrix[2][3]     // ✅ OK (2 ∈ [1,3], 3 ∈ [1,4])
write matrix[4][1]     // ❌ runtime error: array index out of bounds (index=[4, 1], dimensions=[3, 4])
write matrix[1][5]     // ❌ runtime error: array index out of bounds (index=[1, 5], dimensions=[3, 4])
```

A rectangular array with a zero extent reports the shape as well, for example
`index=[1, 1], dimensions=[3, 0]`. The rank-1 form names the single index and
the live count: `index=6, elements=5`.

**Note**: a literal index below 1 is rejected at compile time because it violates
the 1-based rule. An index against a live extent is checked at runtime, since the
extent is a value known only while the program runs.

An index may have **any integer type** — `u32`, `i64`, and so on — not only
`u64`. The access widens it to compare with the live count. `byte` is a raw
octet, not a number, so it is not a subscript type. A non-integer subscript is
a compile error:

```text
ERROR at program.lale:2:9: array index must have an integer type, not 'f64'
```

##### Value Semantics: Copy and Move

An array is a _value_: assigning, passing, or binding it follows ordinary value
rules, but Lale distinguishes **copy** from **move** so ownership is explicit and
the number of allocations stays predictable.

- **Copy — a full independent duplicate.** Binding or assigning from a _named
  place_ (a variable, an element, or a field) makes a **deep copy**: a new buffer
  with the same elements. The source keeps its own buffer, so later changes to
  one never affect the other.

  ```lale
  var a as array of i32 = [1, 2, 3]
  var b as array of i32 = a    // deep copy
  b[1] = 99
  write a[1]                  // 1 — a is untouched
  ```

- **Move — ownership transfers without copying the heap payload.** Binding a
  _temporary_ (a call result, or another expression with no name) **moves** it:
  the array descriptor is copied to the destination, the source becomes
  _moved-from_, and the element buffer (the heap payload) is not copied or
  freed. One allocation, no duplicate.

  ```lale
  fn make() returns array of i32
    var xs as array of i32 = [1, 2, 3]
    return xs
  end fn

  fn take_result() returns nothing
    var c as array of i32 = make()   // move: descriptor copied, elements not copied
    write c[3]                       // 3
  end fn

  take_result()
  ```

  Returning a local also moves it: the caller receives the buffer and the callee
  no longer frees it. Returning a global (or anything stored in static memory)
  instead hands back a heap copy, because that storage must never be freed.

- **Moved-from.** After a value is moved (`return xs`), the source is
  _moved-from_: reading it is a **compile error**. Assigning a fresh value to the
  variable makes it usable again.

  ```lale
  fn pick(flag as bool) returns array of i32
    var xs as array of i32 = [1, 2, 3]
    if flag
      return xs          // moves xs on this path
    end if
    return xs            // moves xs on the other path
  end fn
  ```

  Only when _every_ path that can reach a point has moved a variable is it
  moved-from there; a `return` in one branch never poisons a sibling branch or
  the code after a one-sided `if`.

A literal is constructed directly in the variable it initialises, with no
intermediate temporary.

The compiler may keep a local array's elements in a fixed slot in the current
function call instead of the heap when it can prove the count never changes and
the buffer cannot outlive the call. This storage optimisation is invisible to
the program — reads, writes, copies, and passing work the same way — and is
never a guarantee.

##### Resizing with `grow` and `shrink`

A dynamic array can change its element count after it is created. `grow` appends,
`shrink` removes from the end, and both need an **owning binding** — a variable or
a field that owns its buffer:

```lale
var xs as array of i32 = [1, 2, 3]

grow xs by [4, 5]          // append the value's elements; count is now 5
shrink xs by 3             // drop the last three; count is back to 2
```

Lale requires complete initialisation, so a `grow` must supply a value for every
new slot. The value's own element count **is** the amount: there is no separate
count to write and none to disagree with it. For a uniform fill, the count goes
in the clause instead, and its value is copied into every new slot:

```lale
grow xs by 3 elements filled with 0
```

An amount on its own is an error — `grow xs by 3` does not say what the new slots
hold.

The only standalone amount is the `shrink` one, a count of elements,
`u64 in <elements>`:

```lale
var n as u64 = 2
shrink xs by n             // ✅ a count of elements
// shrink xs by 2<m>       // ❌ the amount must be a count, not a length
```

`grow xs by []` and `shrink xs by 0` do nothing. A **statically** zero
uniform fill is a compile error — there is no element to fill — matching the
rule for a declaration:

```lale
grow xs by 0 elements filled with 0   // ❌ compile error: nothing to fill
```

A **runtime** zero is a no-op, and the fill expression is **not evaluated**:

```lale
var n as u64 = 0
grow xs by n elements filled with tick()   // tick() is not called
```

A `grow` whose value evaluates to `nothing` is **skipped** rather than failing,
which is how an optional read decides whether to append:

```lale
var more as array of i32? = nothing
more = try_read(3 as u64)
grow xs by more        // appends only if `more` has a value
```

A failed resize leaves the array untouched: the new block is built and checked
first, and the descriptor is committed last. `shrink` destroys the dropped
elements, so a `text` element's buffer is released exactly once.

**Rectangular arrays** grow or shrink one dimension at a time, naming it:

```lale
var m as 2D array of i32 = [[1, 2], [3, 4]]

grow dimension 1 of m by [[5, 6]]       // add a row
shrink dimension 2 of m by 1            // drop the last column from every row
grow dimension 2 of m by 2 elements filled with 0   // add two zero columns
```

For a single slice, the outer brackets may be omitted: the value is read as one
rank-1 slice along the other dimension. On the same `2 × 2` matrix,
`grow dimension 1 of m by [7, 8]` adds one row (`[[1, 2], [3, 4], [7, 8]]`),
and `grow dimension 2 of m by [7, 8]` appends one column
(`[[1, 2, 7], [3, 4, 8]]`) — growing columns adds an element to each row, it
does not replace a row.

The dimension is 1-based. A rectangular array is always compact, so a resize
rebuilds its buffer. The plain `grow xs by <value>` form is for rank-1 arrays; a
rectangular array needs `dimension d`, and a rank-1 array rejects it.

A **reference cannot resize**. `grow` and `shrink` need an owning binding, so a
reference cannot resize the caller's array — resize at the call site or through
the origin's owning binding instead. Likewise, while a count-carrying reference
to an array is live, the array is frozen: reassigning it whole, growing it, and
shrinking it are all compile errors (see [References](#references)). Element
writes stay allowed.

#### References

Copying a large value just to read it is wasteful. A **reference** is a
non-owning typed value that points at a value someone else owns: reading or
mutating through it costs nothing and copies no payload. A reference owns
nothing; the origin's owner still releases the payload.

A reference type is written `ref of T` (for example `ref of array of i32`,
`ref of text`, `ref of i32`, `ref of Sample`, or
`ref of lexicon of text to i64`). `T` may be any value type — scalars, `bool`,
`byte`, `char`, `pointer`, `text`, `binary`, arrays, `type` values, enums,
optionals, and lexicons. `void`, another reference (`ref of ref of T`), and a
view (`ref of view of T`) are rejected. An **optional target** is allowed:
`ref of i32?`, `ref of Sample?`, and `ref of array of T?` are storage
references to the optional slot. Read or write the optional with `value at r`;
projections through an optional target are not allowed. `readonly ref of T` is
the read-only capability form.

```lale
fn summarise(r as ref of array of i32) returns u64
    return r.elements
end fn

var xs as array of i32 = [1, 2, 3]
var total as u64 = 0
total = summarise(ref to xs)   // `xs` is not copied
```

**Two representations.** A reference value is always **8 bytes** in the
implementation; what the pointer designates depends on the target type:

| Target type                                                      | What the reference value points at                                                            |
| ---------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| count-carrying: `array of T`, `text`, `binary`                   | a materialised copy of the target's descriptor; the payload bytes stay shared with the origin |
| storage: scalars, `pointer`, `type`, `enum`, `T?`, and `lexicon` | the origin's storage slot                                                                     |

A **count-carrying reference** works through its descriptor copy. Element writes
and in-buffer `text`/`binary` writes change the shared payload; `grow`, `shrink`,
and whole-origin replacement are rejected because the copied descriptor would go
stale. A **storage reference** addresses the origin's single slot: reads and
writes go through that slot, reassignment by the owner is visible through the
reference, and member and index projections are writable lvalues. A writable
`ref of lexicon` may insert, overwrite, and remove entries (including internal
buffer reallocation) through the origin's descriptor; whole-lexicon replacement
through `value at r = other` is rejected.

`ref to x` creates a reference to an existing stored value:

```lale
fn use_references() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs             // count-carrying
    write r.elements
    var n as i32 = 7
    var rn as ref of i32 = ref to n                       // storage
    value at rn = 9                                       // writes n
    write n                                               // 9
end fn
```

`ref to x` requires an **addressable, stable storage location** — a variable, a
field, an array element, or a stored subobject (`m[i]`) — or a pure `text` /
`binary` literal. A temporary — a call result, an array literal, a
runtime-composed string, or `value of …` — is rejected. A literal's bytes live
in immutable static storage, so `ref to "literal"` yields a `readonly ref of
text`, and `ref to 0x[...]` yields a `readonly ref of binary` (or of `byte` for
a single-byte literal); assigning it to a writable `ref of text` is a compile
error. A pure `text` or `binary` literal may also be passed
directly where a `readonly ref` of that type is expected. Take a mutable
reference from a variable or another addressable stored value. Owning values
and references never convert implicitly, apart from that literal exception.

A reference reads exactly like the value it points at: indexing, `.elements`,
`.dimensions`, `.rank`, `.ptr`, `.capacity` (rank 1), `size of`, `.bytes`,
`.chars`, and `write` all work. Writing through a writable reference changes
the origin:

```lale
fn write_through_reference() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    r[1] = 99
    write xs[1]        // 99
end fn
```

**`value at` and `unsafe value at`.** Every reference supports `value at r`
(read the target) and, unless it is `readonly`, `value at r = v` (write the
target):

- For a **storage reference**, `value at r` reads the current value in the
  origin slot and `value at r = v` writes it. An optional target follows the
  ordinary assignment-wrap rule. Member and index projections are lvalues:
  `r.field = v` writes the origin's field and `r[i] = v` writes the origin's
  element.
- For a **count-carrying reference**, `value at r` returns an owned snapshot
  copy of the origin (`O(n)` for an array, `text`, or `binary`). `value at r = v`
  is rejected because it would replace the whole origin.
- For a **lexicon target**, the key operations (`key in r = v`, `remove key from
r`, `key in r`, `key in r exists`, `r.elements`, and `loop over r with …`)
  operate on the origin; whole-lexicon replacement through `value at r = other`
  is rejected.

Safe `value at` requires a reference. Raw pointers use `unsafe value at p`,
which requires a `pointer` (see [Pointers](#pointers)); the two forms are not
interchangeable.

**`readonly`.** `readonly ref of T` denies every write through the holder:
`value at r = v`, element and field writes, `grow`, `shrink`, and lexicon
insertion or removal are compile errors. It denies writes through _this
reference_, not changes made by the origin's owner or another writable
reference. The reference variable itself can still be rebound to another
origin. A writable reference may be passed or assigned where a `readonly` one
is expected; the reverse is rejected, and a writable reference cannot be
obtained through a `readonly` reference. The modifier is **`readonly`, not
`const`**; there is no runtime flag in the reference value.

**`copy of x`.** `copy of` is the mirror of `ref to`: it produces an owned copy
from a reference, or an explicit deep copy from an owning value. It works for
every value type: scalars and pointers copy by value, and owning values
(`text`, `binary`, arrays, `type` values, enums, optionals, and lexicons) are
deep-copied into independent storage. `copy of` is an expression operator, not
a type; `copy of T` is not a type.

```lale
fn copy_back_to_owned() returns nothing
    var xs as array of i32 = [1, 2, 3]
    var r as ref of array of i32 = ref to xs
    var owned as array of i32 = copy of r
    var independent as array of i32 = copy of xs
    write owned.elements
    write independent.elements
end fn
```

**Freeze and escape.** References are safe to use because the compiler
prevents their origin from being replaced or resized while they are live:

1. _Count-carrying references freeze their origin._ Binding a count-carrying
   `ref of array` / `text` / `binary` to a variable, parameter, or field sets
   the conservative `taken` mark: reassigning, growing, or shrinking the origin
   is a compile error for the rest of the function, even if the reference is not
   used again. Element writes stay allowed because they change the shared
   buffer; replacing an element that owns its own buffer is frozen. The same
   rule applies to a sub-object: `ref to rows[1]` freezes that row, so
   `rows[1] = other` is rejected while writes inside it (`rows[1][2] = 0`) are
   allowed, a sibling `rows[2] = other` stays allowed, and resizing `rows` is
   rejected, because it moves the row the reference points at. A **transient**
   count-carrying reference — an ordinary call argument or the operand of
   `copy of` — is consumed by the expression and does not set the mark. Storage
   references do not set a `taken` mark and do not freeze their origin for the
   rest of the function; the operation-scoped origin-slot freeze for a lexicon
   mutation through a reference receiver is separate (see
   [Evaluation Order and Freezing](#evaluation-order-and-freezing)).

2. _References never escape their function._ A reference may not be returned
   or stored in long-lived storage — a global or suite variable — and a value
   that carries a reference inside a `type`, enum, optional, array, or lexicon
   cannot be returned or stored there either. Collections cannot hold
   references (`array of ref of T` and `lexicon of text to ref of T` are
   rejected); a single `type` field may hold a reference, but a value of that
   type cannot escape. Returning a reference received as a parameter, or one
   returned by FFI, is rejected for the same reason. A **count-carrying**
   reference to a global is allowed only when that global is module-private
   (never exported or imported), never has its address taken, and is never
   replaced or resized anywhere in the module — and the same replacement proof
   applies to sub-objects: while `ref to g[2]` is live, `g = …` and `g[2] = …`
   are rejected, but `g[1] = …` is allowed, because an element write changes the
   buffer the reference already points at. A **storage** reference may point at
   any global or imported variable of a storage-target type: its slot address is
   stable for the whole run, reassignment updates the same slot, and writes are
   visible through the reference.

`text` and `binary` support the same model:

```lale
fn copy_text_through_reference() returns nothing
    var s as text = "hello"
    var rs as ref of text = ref to s
    write rs.bytes        // 5, without copying the string
    var copied as text = copy of rs
    write copied          // hello
end fn
```

#### Lexicons

A **lexicon** is Lale's built-in key-value container. Each entry pairs a _key_ —
a `text` value chosen when the program runs — with a _value_ of one declared
type. A table of abbreviations, a signal name → pin number map, an error code →
message catalog, or a word → count tally all have the same shape: the keys are
runtime data, and every entry holds the same type of value.

A lexicon sits between `type` and `array of type`:

| Data shape                                                                            | Example                                                                    | Right home                                                                               |
| ------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- |
| Keys known when you write the program; fields of possibly different types and units   | heater settings (temperature `°C`, power `W`, duty cycle `%`, name `text`) | **`type`** — fixed fields, per-field types and units, checked at compile time            |
| Keys are an open set of runtime data; each entry is one value of one type             | abbreviation table, signal name → pin, error code → message, word → count  | **`lexicon`**                                                                            |
| Keys are open runtime data, but each entry is a multi-field record handled as a whole | an address book of contacts                                                | **`array of type`** (records; look up by scanning, or keep an auxiliary `lexicon` index) |

Use `type` for a fixed set of names that are part of the program's design. Use
`lexicon` when the names arrive at runtime and every entry is a single value of
one type. Use `array of type` when each entry is a whole record and you usually
process the collection as a sequence; looking one record up by a field is then a
scan, or a separate `lexicon` index into the array.

##### Declaring a Lexicon

The type is `lexicon of <key-type> to <value-type>`. In Lale 1.0.0 the key type
is restricted to `text` by a compiler check — `lexicon of u64 to text` is a
compile error that cites the 1.0.0 restriction. The value type may be any Lale
type except a reference (`ref of T`) or a view (`view of T`), directly or through
a struct, enum, array, or nested lexicon.

```lale
var abbreviations as lexicon of text to text =
{
    "IETF": "Internet Engineering Task Force",
    "QoS": "Quality of Service",
    "RTFM": "Read the field manual",
}
```

The value type may be optional, nested, or carry a physical unit:

```lale
var cached as lexicon of text to f64? = {}                     // optional values
var groups as lexicon of text to lexicon of text to i64 = {}   // a lexicon of lexicons
var zoneTemps as lexicon of text to f64 in <°C> =
{
    "zone 1": 21.5,
    "zone 2": 22.9,
}

var byRoom as lexicon of text to array of text = {"lab": ["scope", "meter"]}
var rooms as array of lexicon of text to i64 = [{"a": 1}, {"b": 2}]
var groups2 as lexicon of text to lexicon of text to i64 = groups
```

- **Units apply to every value.** `in <unit>` after the value type annotates the
  value type as a whole, exactly as `array of f64 in <K>` does. Keys carry no
  unit (they are lookup identities, not quantities). Numeric literals in the
  lexicon's context take the declared unit; a value expression of an incompatible
  unit is a compile-time error; reads yield an optional of the unit-bearing type;
  and the traversal's value variable is inferred with that unit. Unitless entries
  in a literal adopt the declared unit. When the declaration omits `in <unit>`,
  the lexicon value type is unitless and every entry must be unitless; a
  unit-bearing entry is a compile-time unit error. For example,
  `lexicon of text to i64` with entries `1` and `5 <s>` is rejected — declare
  `lexicon of text to i64 in <s>` instead.
- **Optional values are not flattened.** `lexicon of text to text?` stores an
  optional in each entry, so reading it produces a nested optional `text??` (see
  [Optional Types](#optional-types)).
- **Containers nest freely.** `lexicon of text to array of i64`, `array of
lexicon of text to i64`, a struct or enum field of lexicon type, and a lexicon
  inside an optional are all valid types.

Keys compare with `text` equality: byte-exact, case-sensitive, with no Unicode
normalisation. `"Color"` and `"color"` are two different keys, and the empty
text `""` is a valid key like any other.

##### Lexicon Literals

A lexicon literal uses curly braces, one `key: value` pair per entry, and a
trailing comma is allowed:

```lale
var priority as lexicon of text to i32 = {"low": 1, "normal": 5, "high": 9}
var empty as lexicon of text to i32 = {}
```

Curly braces do not delimit statement blocks anywhere in Lale, so a brace group
in expression position is always a lexicon literal; `[]` remains the array
literal. The empty literal `{}` is typed **contextually** — its key and value
types come from the declaration or assignment target. `var x = {}` has no
context and is rejected; use `var x as lexicon of text to i32 = {}` or assign it
to an existing lexicon variable (`x = {}`).

- **Entries evaluate in source order.** Entry 1's key, then entry 1's value, then
  entry 2's key, then entry 2's value, and so on, each exactly once. Side effects
  performed by earlier entries are visible to later entries.
- **Keys may be constant or computed.** A key is any `text` expression, such as
  `prefix ~ "lor"`. A duplicate key that the compiler can resolve — a repeated
  literal, or two folded constant expressions with the same value — is a
  **compile-time error**. If two computed keys collide only at runtime, the later
  entry overwrites the earlier, keeping the earlier entry's position.
- **Insertion order is preserved.** Entries appear in the order they were first
  inserted; overwriting an existing key keeps its position; removing a key and
  inserting it again moves it to the end. The order is reproducible across runs
  and independent of the hash seed.

##### Reading and Membership

Lexicon entries are addressed by the key-first `in` operator family. The same
syntax works for a literal key, a variable, and a computed key:

```lale
var t as lexicon of text to i64 = {"one": 1, "two": 2}

var a as i64? = "one" in t                  // read: present optional
var b as i64? = "zero" in t                 // read: empty optional (`nothing`)
var k as text = "two"
var c as i64? = k in t                      // read: key from a variable
var d as i64? = ("o" ~ "ne") in t           // read: computed key, parenthesised
var present as bool = "one" in t exists     // membership: true
var absent as bool = "zero" in t exists     // membership: false
```

- **A read yields an optional.** `key in lex` has type `T?`, where `T` is the
  lexicon's declared value type (unit included). A present key produces the
  contained value; an absent key produces `nothing`. A missing-key read appends
  **no** error to the error stack. Consume the result with the ordinary optional
  facilities (`has value`, `value of`, `?`) from
  [Optional Types](#optional-types):

  ```lale
  var meaning as text? = "IETF" in abbreviations
  when meaning has value
      write value of meaning
  end when
  ```

- **Membership is explicit.** `key in lex exists` is a `bool` expression: true
  when the key is present. A bare `key in lex` is an optional, never a boolean;
  using it directly as an `if`/`when` guard or logical operand is a compile-time
  error. Use `exists` to ask about the key, and `has value` to consume a value
  you have already read into a variable.
- **Keys are ordinary expressions.** The key may be any expression of type
  `text`, and it is evaluated when the operation runs — not captured when the
  program is compiled. An undefined variable produces the ordinary
  undefined-variable error; a non-`text` key produces the ordinary type error.
- **Binding and spacing.** The key operator `in` binds at postfix level, tighter
  than unary prefix operators. That is why `value of k in lex` parses as
  `value of (k in lex)`. A computed key built with an infix operator must be
  parenthesised: `(prefix ~ "lor") in lex` parses, while
  `prefix ~ "lor" in lex` is a parse error. Like every word operator, `in`
  needs spaces around it: `kin lex` and `k inlex` are identifiers, not the
  operator.
- **Nested optionals are preserved.** When the value type is itself optional
  (`lexicon of text to text?`), a present key holding `nothing` reads as a
  _present_ `text??` whose inner optional is absent, while an absent key reads
  as an absent outer optional. `has value` and `value of` operate one layer at a
  time; `== nothing` tests the outer layer. See
  [Optional Types](#optional-types).

**Contextual words.** `lexicon`, `in`, `exists`, `remove`, and `from` are
contextual: they are recognised as constructs only in the positions described
here and remain usable as ordinary identifiers elsewhere. Existing programs that
use those words as variable, field, or function names keep compiling.

##### Assignment and Removal

`key in lex = value` inserts the key if absent and overwrites the value if
present:

```lale
var t as lexicon of text to i64 = {"one": 1, "two": 2}

"three" in t = 3        // new key: appended to the insertion order
"one" in t = 11         // existing key: value replaced, position unchanged
```

The value must match the declared value type, including its unit. Overwriting
preserves the entry's position; inserting a new key appends it to the end of the
insertion order.

`remove key from lex` removes an entry. It has no value result; removing a
missing key appends an error to the error stack (meaning: key absent):

```lale
var t as lexicon of text to i64 = {"one": 1, "two": 2}

remove "two" from t

when "two" in t exists          // false after the removal
    write "still here"
end when

// Guard a removal when the key may be missing:
when "three" in t exists
    remove "three" from t
end when
```

**The receiver must be mutable storage for assignment and removal.** A read and
a membership test accept any lexicon-valued expression, including a by-value
call result (`"a" in getSettings()` and `getSettings().elements` work).
Assignment and removal need an lvalue that designates writable storage: a
lexicon variable, a writable `ref of lexicon` reference value (including a
reference parameter), an indexed element of an array of lexicons (`rows[1]`),
or a struct field (`cfg.settings`). A `readonly ref of lexicon` is read-only:
reads, membership, and traversal work, but assignment and removal through it
are compile-time errors. A temporary — a by-value call result
(`"a" in getSettings() = 1`) or a literal (`"a" in {} = 1`) — is a compile-time
error, because the mutation would have nowhere to persist.

**A nested lexicon cannot be mutated in place.** `key in lex` yields an optional
temporary, not a mutable lvalue, so `"x" in ("group" in outer) = 1` is a
compile-time error. Read the inner lexicon into a local, mutate the local, and
write it back:

```lale
var inner as lexicon of text to i64 = value of ("group" in outer)
"x" in inner = 1
"group" in outer = inner
```

If the entry was removed between the read and the write-back, the write-back
re-inserts it at the end of `outer`'s insertion order.

##### `.elements`, Members, and Operators

`lex.elements` is a read-only property holding the number of live entries. Its
type is `u64 in <elements>`, the same element-count type as `array.elements`:

```lale
var t as lexicon of text to i64 = {"a": 1, "b": 2}
var n as u64 = t.elements       // 2
```

`.elements` is the **only** member a lexicon exposes. Assigning to `.elements`
(`t.elements = 5`) is a compile error, and every other member name
(`.dimensions`, `.rank`, `.ptr`, `.capacity`, or any user name) is rejected with
a diagnostic. Brackets are positional: `t[1]` is rejected with a diagnostic
that points to `key in t`. A quoted key after a dot (`t."a"`) is a parse error.

A lexicon has no operators other than equality. Arithmetic, ordering, logical
and bitwise operators, `~`, and unary `-`, `not`, and `invert` on a lexicon are
rejected; there is no `count of` or `capacity of` operator.

**Equality is deep content equality.** Two lexicons are equal (`==`) when they
have the same set of keys and, for every key, equal values under the value
type's own equality; `!=` is its negation. Insertion order is not part of a
lexicon's identity, so `{"x": 1, "y": 2} == {"y": 2, "x": 1}` is `true`.
Equality requires both sides to have the same lexicon type, and the value type
must support `==`: scalars, optionals, arrays, structs and enums whose fields
support equality, and nested lexicons qualify; `binary`, and any aggregate
carrying a `binary`, does not, and comparing lexicons of that type is a
compile-time error.

##### Traversal

`loop over` visits the entries of a lexicon in insertion order:

```lale
var abbreviations as lexicon of text to text =
{
    "IETF": "Internet Engineering Task Force",
    "QoS": "Quality of Service",
    "RTFM": "Read the field manual",
}

loop over abbreviations with key and meaning
    write "{key}: {meaning}"
end loop
```

- **The header is fixed in shape and order.** `over` introduces the lexicon,
  `with` introduces the loop variables, and there are exactly two: key first,
  value second. Their names are freely chosen identifiers. Their types are
  inferred from the lexicon's type — the first is `text`, the second is the
  declared value type including its unit — and no annotation is written or
  allowed in the header. `over` and `with` are contextual loop words too; they
  remain ordinary identifiers outside the traversal header.
- **Order and contents.** Iteration visits entries in first-insertion order and
  skips removed entries. The order is reproducible across runs and independent
  of the hash seed. An empty lexicon runs the body zero times.
- **Receivers.** The traversed lexicon may be any lexicon-valued expression: a
  variable, a `ref of lexicon` reference value (including a reference
  parameter), an array element (`loop over rows[i] with k and v`), or a by-value
  call result (`loop over getLex() with k and v`). A `readonly ref of lexicon`
  permits traversal. For a non-variable receiver, the containing storage is
  frozen for the whole traversal: replacing the selected slot, resizing or
  rebinding the containing array or reference, or otherwise moving or replacing
  the traversed lexicon inside the loop is a compile-time error.
- **Fresh variables each iteration.** Both loop variables are bound fresh on
  each iteration under ordinary value semantics; assigning to them does not
  write back to the lexicon, and overwriting an entry elsewhere does not
  retroactively change a binding already made.
- **Ordinary variables, no loop scope.** The loop variables are ordinary
  variables, not scoped to the loop. A name already defined in the applicable
  scope produces the ordinary already-defined-variable diagnostic; there is no
  shadowing.

**Post-loop availability.** Inside the body the loop variables are initialised
in every executing iteration and can be used freely. After `end loop` the body
may have run zero times, so the variables are _potentially uninitialised_ and
any later use is rejected by the ordinary uninitialised-use rule, **unless the
compiler can prove the traversed lexicon contains at least one entry at the
traversal point**. The proof accounts for:

- intervening direct mutations of the traversed lexicon;
- reachable operations through reference values (calls) that could mutate it;
- reachable global accesses (a called function could mutate a global lexicon
  without receiving it as a parameter);
- recursive reference-forwarding chains the compiler cannot prove safe.

A non-empty literal initialiser with no intervening operation that could empty
or replace the lexicon is accepted. A by-value call result is treated
conservatively as potentially empty, and a traversal of a global lexicon is
usually unprovable because any call in the loop body could reach it. Capture the
last iteration's bindings inside the loop when you need them afterwards.

**Structural mutation of the traversed lexicon is a compile-time error.** Inside
the lexicon's own traversal, the following are rejected:

- assigning to the traversed lexicon (`key in lex = value` — every assignment,
  because whether the key exists is a runtime fact);
- removing an entry (`remove key from lex`);
- replacing the traversed lexicon itself (`lex = other`);
- passing it to a function that could mutate it — directly, transitively
  through reference parameters, or through a global variable in any reachable
  function, even when the argument is passed by value;
- for a non-variable receiver (`rows[i]`), replacing that slot, resizing or
  rebinding the containing array or reference.

The diagnostic names both the mutation site and the active traversal, and
proposes making the change on a copy. **Reads remain allowed** (`key in lex`,
`key in lex exists`, `lex.elements`), as does **any operation on a different
lexicon**, including structural mutation through a `ref of lexicon` reference
to it.

The canonical way to update a lexicon while visiting it is **collect, then
mutate**: gather the keys or values you need in the first pass, and apply the
updates after `end loop`.

```lale
var scores as lexicon of text to i64 = {"alice": 5, "bob": -2}
var negatives as array of text = []

loop over scores with key and score
    when score < 0
        grow negatives by [key]
    end when
end loop

loop var i as u64 from 1 to negatives.elements
    remove negatives[i] from scores
end loop
```

`exit loop` and `rewind` work in a traversal body as in any other loop.

The traversal restriction is enforced entirely at compile time. No runtime check
runs per iteration, and a program that compiles cannot invalidate its own
traversal.

##### Evaluation Order and Freezing

Every lexicon operation evaluates its expressions **exactly once**, **receiver
first**, and modifies the lexicon only after all required expressions have
succeeded:

| Operation                         | Evaluation order                                                          |
| --------------------------------- | ------------------------------------------------------------------------- |
| Read (`key in lex`)               | receiver, then key                                                        |
| Membership (`key in lex exists`)  | receiver, then key                                                        |
| `.elements`                       | receiver                                                                  |
| Assignment (`key in lex = value`) | receiver, then key, then value                                            |
| Removal (`remove key from lex`)   | receiver, then key                                                        |
| Literal construction              | entry 1 key, entry 1 value, entry 2 key, entry 2 value, … in source order |

The syntax writes the key first (`key in lex`), but the receiver is evaluated
first so the container being operated on is established before the key and
value expressions run. A read or membership test captures the receiver value
when it is evaluated and uses that captured value for the lookup even if the key
expression reassigns the receiver variable; reads do not freeze the receiver.

**Mutations freeze the receiver.** For `key in lex = value` and
`remove key from lex`, the receiver variable is **frozen** from the moment it is
captured until the operation completes: reassigning it — directly, through a
reference parameter at a callee, or through a global in any reachable function —
while the key or value expression is being evaluated is a compile-time error (a
_freeze violation_). The frozen receiver is still readable. This keeps the
mutation target unambiguous: the operation mutates the receiver object captured
before its operands ran.

**Reference receivers have an origin-slot freeze.** When the receiver is a
`ref of lexicon` reference variable, the receiver variable is frozen as above
and the **origin storage slot** it addresses is frozen as well, from receiver
evaluation through the operation's completion. Replacing the value at that
slot during key or value operand evaluation — assigning the origin variable,
writing through another reference, or calling code whose conservative summary
can reach such a replacement — is a compile-time error (a freeze violation).
The origin-slot freeze is **operation-scoped** and does not set the
function-scoped `taken` mark: reassigning the origin before or after the
operation is allowed, and a read or membership test through a reference
receiver does not freeze the slot. Passing an unknown-origin reference (such as
one received as a parameter) conservatively freezes any slot of the target
type. The same rule applies when the receiver is a reference projection such as
`r.field` or `rows[i]`.

For a **compound receiver** such as `key in rows[i] = value`, freezing applies
on two levels:

1. the outer array variable `rows` is frozen from the start of receiver
   evaluation — before `i` is evaluated — so it cannot be reassigned, grown, or
   shrunk while the index, key, or value is evaluated;
2. the selected element `rows[i]` is captured by reference and frozen at the
   element level, so replacing that element (including through a call whose
   target index the compiler cannot prove different) is a compile-time error
   during key and value evaluation. Mutating the _contents_ of the captured
   lexicon is allowed, and replacing a provably different constant slot is an
   ordinary operand side effect.

When a value expression would need to modify the receiver, the canonical
spelling is **bind the result first, assign second**:

```lale
var v as i64 = compute_value()
"key" in registry = v
```

**Atomicity.** The operation itself is atomic: a failed insertion, replacement,
or removal leaves a new key absent, preserves an existing key's value as it was
immediately before the operation, and never exposes a partially constructed
lexicon. Side effects performed by evaluating the receiver, key, or value
expressions — including side effects on the lexicon itself — are ordinary
evaluation effects and are **not** rolled back.

##### Value Semantics, Copy, and Move

Lexicons follow the container ownership rules of LDP-0013 with **two
lexicon-specific rules, both consistent with LDP-0013 (and differing from the
array rules where noted)**:

- **Copying is deep.** Assigning a lexicon from another variable, element, or
  field makes an **independent copy**: a fresh descriptor and fresh internal
  buffers, with every key and value copied recursively (nested `text`, arrays,
  structs, enums, and lexicons included). Mutating the copy never affects the
  source. Passing a lexicon lvalue to a by-value parameter copies it.
- **Temporary values move.** Binding or passing a by-value call result or other
  temporary **moves** the lexicon — ownership transfers without copying the heap
  payload: the fixed-size descriptor is copied to the destination, the source
  becomes _moved-from_, and the entry and index buffers (with the keys and
  values inside them) are not copied. Returning a lexicon transfers ownership
  (or produces an owned copy when the storage cannot outlive the call);
  reassignment releases the old value before storing the new one.
- **Automatic destruction.** The compiler destroys every lexicon and its owning
  entries exactly once, recursively, at scope exit, on overwrite, on removal, and
  at program exit for globals. You never free a lexicon manually.

**Rule 1 — content mutation through a reference to a lexicon.** A writable
`ref of lexicon of K to V` reference (a reference parameter declared with that
type, or any other reference value of that type) receives the address of the
origin's single lexicon descriptor and may mutate its contents — insert,
overwrite, remove, including reallocating the internal entry and index buffers:

```lale
fn register(names as ref of lexicon of text to i64, key as text, value as i64) returns nothing
    key in names = value
end fn

var pins as lexicon of text to i64 = {}
register(ref to pins, "GPIO_PIN_A17", 17)
write pins.elements      // 1
```

The reference addresses the origin's descriptor. The origin's own binding is not
replaced through the reference (`value at names = other` is rejected), no
reference or view to an individual entry exists, and a failed mutation leaves
the origin's lexicon observably unchanged. Rebinding the reference variable
itself (`names = ref to another`) changes which lexicon it designates; it does
not replace the origin's binding. A `readonly ref of lexicon of text to V`
permits reads, membership, and traversal only and rejects insertion, removal,
and every other write through the reference. `ref of lexicon of text to V` and
`readonly ref of lexicon of text to V` are valid 1.0.0 types (LDP-0012,
LDP-0013). The value type of a lexicon also cannot be a reference or view,
directly or inside another type.

A reference to an array of lexicons mutates the captured element's contents the
same way, and a mutation through a reference receiver has the operation-scoped
**origin-slot freeze** described under
[Evaluation Order and Freezing](#evaluation-order-and-freezing).

**Rule 2 — no static representation.** Unlike arrays, a lexicon is never
folded into static data or lowered to a stack slot: every lexicon — including a
module-level one — always has its normal runtime representation (a descriptor
plus heap buffers). The runtime is described under
[Lexicon Performance and Memory](#lexicon-performance-and-memory).

**Nested lexicons use copy-out / mutate / write-back.** Because a read yields an
optional temporary, `"x" in ("group" in outer) = 1` is a compile-time error;
read the inner lexicon into a local, mutate the local, and write it back.

##### Module-Level Lexicons

A module-level lexicon follows the compile-time-constant initialiser rule for
globals: its initialiser must be a literal or an expression over constants, so
no cross-module initialisation-order dependency can arise. A function-return
initialiser is a compile error.

Unlike other globals, a lexicon is not folded into static data. The compiler
builds its normal runtime representation once at module load, in dependency
order, before top-level code runs. If that construction involves an allocation
that cannot be granted, the runtime emits a diagnostic and **aborts before
top-level code runs**: no partially initialised global becomes observable, and
the failure does not surface as an ordinary error-stack continuation (module
load precedes the code that would consume the error stack).

`unsafe decl` is not permitted for a lexicon — an uninitialised lexicon would be
an owning container with uninitialised internals. Declare an empty one with
`{}`. An exported lexicon is shared by reference when imported, like any other
imported variable, and it may be passed as `ref to lex` to a reference-typed
parameter on the same terms as a global array passed as a reference.

##### Errors

Lexicon operations use Lale's language-wide error stack; there is no
lexicon-specific error mechanism. See [Error Stack](#error-stack) for how
messages are collected and drained.

- A **missing-key read** (`key in lex`) returns `nothing` and appends **no**
  error.
- `key in lex exists` returns `false` and appends **no** error.
- A **missing-key removal** (`remove key from lex`) appends an error whose
  meaning is "key absent" and performs no mutation.
- A **failed insertion or replacement** (for example, allocation failure)
  leaves the lexicon unchanged — a new key is not inserted and an existing key
  keeps its value — and appends an error.
- A **failed literal construction** destroys the temporary under construction,
  so no partially initialised lexicon becomes observable, and stops with a fatal
  diagnostic; side effects of entries already evaluated remain.

**Three asymmetries to remember.**

1. A bare `key in lex` is an optional, never a boolean. Membership is
   `key in lex exists`.
2. A missing-key **read** yields `nothing` silently, while a missing-key
   **remove** appends an error. Guard a removal with
   `when key in lex exists`.
3. After `end loop`, traversal variables are possibly uninitialised unless the
   compiler proved the lexicon non-empty at the traversal. Capture what you need
   inside the loop.

##### Lexicons and C FFI

A lexicon has no C layout and Lale 1.0.0 defines no serialisation format for it.
`lexicon of …` is rejected as a parameter or return type of `import fn` and
`export C fn` — including when nested inside a struct, enum, optional, or array.
To pass lexicon data to C, walk the lexicon in Lale with the insertion-order
traversal, collect or build whatever representation the C interface uses (a
binary record, a pointer plus count, or any encoding of your choosing), and
pass that explicitly. The encoding is a library matter, not part of the built-in
type's contract. See
[C Foreign Function Interface (FFI)](#c-foreign-function-interface-ffi).

##### Output and Debugging

`write` (and string embedding) renders a lexicon as a values-only map: text-keyed
levels use `"key": value`, nested lexicons recurse, and an empty lexicon is
`{}`. A non-text key (reserved for a future key type) would use the pair form
`key => value`. `debug` uses the same shape, adding `type` and optional bare
`unit` metadata for scalar values, and it keeps the metadata on struct fields.

```lale
var abbreviations as lexicon of text to text =
{
    "IETF": "Internet Engineering Task Force",
    "QoS": "Quality of Service",
}
write abbreviations
// {"IETF": "Internet Engineering Task Force", "QoS": "Quality of Service"}
```

`write` prints values only — no type and no unit. `debug` prints bare units
(`"unit": "°C"`, not `"<°C>"`) and omits `"unit"` when a value has none.
Binary values in formatted output print by default as uppercase hexadecimal
digits with no prefix (quoted inside composites). The T-059 placeholder such as
`binary object 1 (4 bytes)` remains available through `format summary`: the
number is assigned per output operation in first-encounter order, equal contents
share a label, and the numbering resets for each print.

##### Lexicon Performance and Memory

- **Lookup, insertion, overwrite, and removal are expected O(1)** in the number
  of live entries — a _hash table_ (a structure that turns each key into a
  number used to find its entry quickly) averages constant time. Hashing and key
  comparison cost is proportional to the key's UTF-8 byte length; copying,
  destruction, and equality also include the recursively owned contents of the
  values.
- **Small lexicons use a linear scan.** Up to 8 live entries, lookup scans the
  entry buffer directly and no index buffer exists. Crossing that size builds
  the hash index; falling back to 8 or fewer compacts the entries and frees the
  index.
- **Capacity is a high-water mark.** The internal buffers do not shrink while
  the lexicon is non-empty; the memory retained reflects the peak size it
  reached, not its current entry count. A lexicon that grew large and then lost
  most entries keeps its buffers until it becomes empty, is destroyed, or is
  deep-copied. To reclaim peak memory, copy it into a fresh binding and release
  the old one.
- **Traversal is O(live).** It scans the entry buffer in insertion order and
  skips removed slots; removed entries are compacted away as the lexicon shrinks.
- **Hash seeding.** Each process chooses a random 128-bit hash seed from the
  operating system's entropy source before the first lexicon is created, and
  mixes it into every key hash. This mitigates _hash-flooding_ attacks (keys
  chosen to collide and degrade lookups toward O(n)). Insertion order, lookup
  results, equality, and `.elements` never depend on the seed — only probe
  counts and timing do. On a platform without an operating system the port must
  obtain entropy from a hardware source first (an on-chip RNG or entropy
  register); a documented deterministic fallback is permitted only when the
  target offers no entropy source, and that fallback provides no meaningful
  protection against an attacker who knows the seed.

#### Pointers

Lale has a single `pointer` type for data—all data pointers are raw (untyped):

```lale
var bar as f32 = 42.0
var p as pointer = pointer to bar      // create pointer
var val as f32 = 0
val = unsafe value at p     // dereference (type from context)
var bits as u32 = 0
bits = unsafe value at p    // same pointer, different interpretation
```

##### Why Is `unsafe value at` Unsafe?

Unlike array access (`arr[i]`), which is automatically bounds-checked at runtime, `unsafe value at p` reads or writes the raw memory address stored in `p`. There are no safety nets:

- **No bounds checking**: You can read or write past the end of an allocation
- **No type checking**: The same pointer can be reinterpreted as any type
- **No lifetime checking**: You can read memory after it has been freed (use-after-free)
- **No null checking**: Dereferencing a null pointer is undefined behavior

The `unsafe` keyword is required at every dereference site so that code reviewers can grep for these risks, and so that the programmer pauses before writing raw pointer operations.

The `pointer to` operator creates a pointer to any variable. The `unsafe value at` operator dereferences a raw pointer, with the target type determined by the assignment context. Safe `value at` and `copy of` operate on references, not raw pointers; see [References](#references).

##### Why Raw Pointers Instead of Typed Pointers?

1. **Same size on target platform**: All pointers occupy the same number of bytes (8 on 64-bit, 4 on 32-bit). The type of pointed-to data doesn't affect pointer storage.

2. **Type determined at dereference**: The type is explicit where it matters—at the point of use (`var val as f32 = unsafe value at p`). This makes code self-documenting without requiring the pointer declaration to track type information.

3. **Simpler type system**: Avoiding typed pointers (`pointer to T`) eliminates either:
   - Complex structural typing in the type system, or
   - Rust-style lifetime tracking

4. **Explicit unsafe behavior**: Raw pointers make dangerous operations (bit reinterpretation) explicit. The multi-step pointer path creates friction proportional to the danger, naturally guiding you toward safe type conversions (`x as u32`) instead.

5. **FFI (foreign function interface) compatibility**: Raw pointers map directly to C's `void*`, simplifying calls into C without type-conversion boilerplate.

Function pointers are the one deliberate exception to "raw pointers only": a function pointer uses the typed `fn (...)` form, not the raw `pointer` type, because an indirect `call` needs the parameter types that an opaque pointer cannot carry. See [Function Pointers](#function-pointers) and [ARCHITECTURE.md §5.14](ARCHITECTURE.md#514-raw-pointers-only).

##### Type Tracking

While the grammar has only raw pointers, the compiler internally tracks the underlying type of each pointer for validation. The `unsafe bitcast` operator makes bit reinterpretation explicit while allowing compile-time verification of bit-width compatibility.

For detailed design rationale, see [ARCHITECTURE.md § 5.14 Raw Pointers Only](ARCHITECTURE.md#514-raw-pointers-only).

#### Function Pointers

A **function type** is written `fn (params) returns ret` and names a typed,
non-capturing code pointer. Parameter and return units are part of the type:
`fn (f64 in <m>) returns f64 in <s>`.

```lale
fn compare(a as i32, b as i32) returns i32
    return a - b
end fn

var cb as fn (i32, i32) returns i32 = pointer to compare
var inferred = pointer to compare
var result as i32 = call cb(30, 12)
```

`pointer to <name>` yields the typed function pointer instead of a raw `pointer`
when `<name>` is a Lale function or an `import fn signature` extern. A function
pointer can be stored in a variable, parameter, return value, struct field, or
array, and is called through the explicit `call cb(args)` form. The bare
`cb(args)` spelling is rejected — it would read like a direct call and hide the
indirection. Closures and anonymous functions are not supported; only addresses
of named functions can be taken.

Function pointers are safe to store globally: code pointers do not point at a
stack frame. A function type is a type, not a value, and cannot be dereferenced
with `value at`. Function pointers can be stored, passed, returned, and called;
they cannot be compared or used with operators.

#### Pointer Arithmetic

Lale supports C-compatible pointer arithmetic for systems programming:

```lale
var ptr as pointer = pointer to arr[1]
var offset as u64 = 8

// Pointer addition/subtraction (returns pointer)
var ptr_next as pointer = ptr + offset      // Move pointer forward by 8 bytes
var ptr_prev as pointer = ptr - offset      // Move pointer backward by 8 bytes

// Pointer difference (returns signed i64)
var diff as i64 = 0
diff = ptr_next - ptr_prev       // Distance between pointers (can be negative)
```

##### Operations Allowed

- `ptr + u64` → `pointer` (move pointer forward)
- `ptr - u64` → `pointer` (move pointer backward)
- `ptr1 - ptr2` → `i64` (compute byte difference, may be negative)

##### Not Allowed

- `u64 + ptr` (addition not commutative for pointers)
- `ptr + ptr` (nonsensical)
- `ptr * u64`, `ptr / u64`, etc. (invalid operations)

##### Bounds Checking

Result pointers must remain in-bounds or one-past-end. Violating this creates undefined behavior. Lale places bounds checking responsibility on the programmer, following Rust's `unsafe` model for systems-level code.

#### Allocation

Lale provides `allocate` and `release` as built-in keywords for heap memory management:

```lale
var buf as pointer = allocate(1024 as u64)   // Allocate 1024 bytes
release buf                                   // Free the allocation
```

- `allocate(size)` — takes a `u64` size expression, returns a `pointer` to newly allocated heap memory.
  Can be used anywhere an expression is expected (variable initializers, function arguments, etc.).
- `release ptr` — takes a pointer expression, frees the corresponding heap allocation.
  Must be used as a statement by itself.

Both keywords compile directly to the `__lale_malloc_u64` / `__lale_free_pointer` FFI hooks. These hooks are distinct from the stdlib's `__lale_malloc` function, which wraps C `malloc` for use from Lale code.
The `on exit` keyword defers execution of a statement until the current scope exits, enabling automatic cleanup of allocations.

The compiler checks that every `allocate` in a function (and in a `test case`, which is a
function-like scope) has a matching `release` or `on exit release` on every path. Branches
are joined conservatively, so a release that runs only in one branch of an
`if`/`when`/`match`/`switch` — or only inside a loop body that may run zero times — does
not count. Module-level allocations are outside this per-function check. A compile-time
warning is emitted if an allocation is not released on every code path:

```lale
fn leaky() returns nothing
    var buf as pointer = allocate(1024)
    // ⚠️ warning: 'buf' is allocated via allocate() but not released on every code path
end fn
```

Reassigning a pointer variable with `allocate()` without first releasing the previous
allocation also produces a warning:

```lale
buf = allocate(2048)
// ⚠️ warning: reassignment overwrites a previous allocate() without releasing it first
```

Releasing the same pointer variable twice (explicitly or via a combination of `release`
and `on exit release`) and dereferencing a pointer after an explicit `release` in the same
function also produce warnings. These apply to any pointer variable, including a function
parameter that was not allocated in the same function.

#### Memory Safety

> **`text` is a special type.** The Lale compiler takes full responsibility for
> memory management of the `text` type. String embedding, type-to-string
> conversions, and concatenation all allocate heap memory behind the scenes.
> The compiler automatically frees `text` data at scope exit — you never write
> `release` for a string. A string literal passed to a `ref` or `readonly ref of
text` parameter (or written `ref to "..."`) uses static literal storage, so it
> allocates nothing. One case is not auto-freed: a computed temporary string
> built by embedding, concatenation, or conversion and passed **straight** to an
> ordinary by-value function argument (`consume("{x}")`) is neither named nor
> an output statement, so it leaks one allocation per call. Bind it to a
> variable first (`var line as text = "{x}"`), then pass `line`. This is an
> intentional, documented compromise: simplicity of use wins over strict
> explicitness.
>
> For raw pointer allocations, use `allocate` and `release`:
>
> ```lale
> var buf as pointer = allocate(1024 as u64)
> on exit release buf
> ```
>
> The `on exit` keyword pairs `allocate`/`release` naturally for automatic cleanup at scope exit.
>
> The `text` type is defined in `builtins.lale` (visible, single source of
> truth). The compiler guarantees correct construction, tracking, and
> deallocation. See [TODO.md](TODO.md) § Programmer Silent Errors for
> remaining work.

Lale provides _pragmatic_ memory safety — a narrow, compile-time escape check — without garbage collection or complex lifetime annotations. The rule is simple:

##### References to Local Variables Must Not Escape the Function

| Allowed                                  | Forbidden (enforced)                                                  |
| ---------------------------------------- | --------------------------------------------------------------------- |
| `pointer to x` used within same function | `return pointer to localVar`                                          |
| `pointer to x` passed to function call   | Store `pointer to localVar` in a global                               |
| `return p` where `p` is a parameter      | `return p` or `global = p` where `p` was set to `pointer to localVar` |

> **Known limitation:** storing `pointer to localVar` into a struct/type that
> later escapes is **not** detected. The check is also syntactic in places — it
> does not follow a pointer through an alias such as `q = p`.

This works because:

- Pointers to global variables live forever → always safe.
- Pointers passed as parameters are _assumed_ to come from the caller's scope (longer-lived) → treated as safe. This assumption is **not verified** across a call boundary.
- A pointer variable assigned `pointer to localVar` is tracked and treated as pointing to short-lived data.
- Only `pointer to localVar` creates a pointer to short-lived data → forbidden to escape this function.

> ⚠️ **Inter-procedural escape gap.** The rule is per-function. A callee that
> stores a pointer it received as a parameter is not flagged, even when the
> caller passed `pointer to localVar`. Closing this would require whole-program
> escape analysis, which Lale intentionally does not do.

```lale
var leaked as pointer = null    // global

fn capture(p as pointer)
    leaked = p                  // ⚠️ not flagged: p is a parameter
end fn

fn boom()
    var x as i32 = 42
    capture(pointer to x)       // allowed: pointer-to-local passed to a call
end fn                           // after return, `leaked` dangles
```

> Raw `allocate`/`release` pointers get a compile-time _warning_ for obvious
> double-`release` and use-after-`release` dereference. This is a warning, not
> a guarantee — it follows straight-line paths and joins branches conservatively,
> but it does not track pointer aliases or inter-procedural misuse.
>
> The `unsafe` keyword is just a label that marks dangerous operations so you
> can search for them in your code. It does not mean the rest of your code is
> automatically safe.

```lale
// ERROR: Cannot return pointer to local variable
fn bad() returns pointer
    var x as i32 = 42
    return pointer to x  // Compile error!
end fn

// OK: Returning pointer received as parameter
fn ok(p as pointer) returns pointer
    return p
end fn

// OK: Using pointer to local within same function
fn alsoOk() returns i32
    var x as i32 = 42
    var p as pointer = pointer to x
    return unsafe value at p
end fn
```

---

### Physical Units

Lale performs dimensional analysis at compile time. Attach units to numeric values using angle brackets:

```lale
var distance as f64 in <m> = 100
var time as f64 in <s> = 10
var speed as f64 = distance / time    // Inferred: <m/s>
```

#### Unit Syntax

| Syntax      | Meaning                   |
| ----------- | ------------------------- |
| `<m>`       | meters                    |
| `<m/s>`     | meters per second         |
| `<m/s²>`    | meters per second squared |
| `<kg⋅m/s²>` | Newtons (force)           |
| `<m²>`      | square meters             |
| `<m⁻²>`     | inverse square meters     |
| `<kg⁻³>`    | inverse cubic kilograms   |

You can use Unicode superscripts (`²`, `³`, `⁻¹`) or caret notation (`^2`, `^-1`).

The division operator inside angle brackets can be `/`, `÷` (division sign), `⁄` (fraction slash, U+2044), or `∕` (division slash, U+2215). All four produce identical normalizations:

```lale
var a as f64 in <m/s>  = 10
var b as f64 in <m⁄s>  = 10  // U+2044 fraction slash
var c as f64 in <m∕s>  = 10  // U+2215 division slash
var d as f64 in <m÷s> = 10  // U+00F7 division sign
```

Multiplication inside angle brackets can be `*` or `⋅` (dot operator, U+22C5).

Division binds the rest of the unit into the denominator (physics convention):
`<kg/m⋅s²>` is `kg/(m⋅s²)` and `<m²/s²⋅K>` is `m²/(s²⋅K)`.

#### How Division Works in Units vs. Expressions

The `/` symbol means two different things in Lale depending on where it appears: inside a physical unit annotation (like `<m/s²>`) or inside an ordinary expression (like `x / y`). This is not an accident or a bug — it follows two different real-world conventions.

##### The Single-Line Division Is Ambiguous

Written on one line, `/` is ambiguous. Consider:

```text
a / b * c
```

Does this mean "divide `a` by `b`, then multiply by `c`", or "divide `a` by the whole `b * c`"? On a single line, there is no way to tell without an extra rule. Different communities have picked different answers:

1. **Programming languages** (and ordinary school arithmetic) treat `/` and `*` as having the same priority, and read them left-to-right. So `a / b * c` means `(a / b) * c`. This is what Lale does in **expressions**.

2. **Physics and engineering** (the SI unit system) treat `/` as the word _"per"_. Everything written after the `/` is the **denominator** — the bottom of the fraction. So in a unit, `m²/s²⋅K` means "square meters divided by (second squared times kelvin)", that is `m²/(s²⋅K)`. This is what Lale does in **units**.

3. **Pure mathematics** mostly avoids the problem by writing a fraction with a horizontal bar, so the top and bottom are visually separate and there is nothing to argue about.

##### The Official Rules Agree It Is a Problem

The SI Brochure and ISO 80000-1 (the rulebooks for writing units) say the same thing: a `/` should **not** be followed by a multiplication sign on the same line unless you add parentheses. In other words, `m²/s²⋅K` is exactly the kind of ambiguous writing the standards tell you to avoid. The clear alternatives are:

```text
m²/(s²⋅K)      or      m²⋅s⁻²⋅K⁻¹
```

##### What Lale Does

Lale follows both conventions, each in its proper place:

| Where       | How `/` works                                        | Example                         |
| ----------- | ---------------------------------------------------- | ------------------------------- |
| Units       | "per" — everything after `/` goes in the denominator | `<m²/s²⋅K>` means `m²/(s²⋅K)`   |
| Expressions | same priority as `*`, read left-to-right             | `x / y * z` means `(x / y) * z` |

The two conventions disagree only when a `/` is immediately followed by a multiplication sign (`*` or `⋅`). Lale handles that case by _choosing a meaning_ instead of leaving it open: inside a unit, the `/` wins and pulls everything after it into the denominator.

There is also the question of repeated `/`, as in `kg/m/s`. Lale forbids more than one `/` in a unit, because that spelling has no agreed meaning in physics. It does not ask for — and does not allow — parentheses inside a unit annotation: the single `/` already fixes the meaning, so parentheses are never needed. If you need to be explicit, use negative exponents:

```text
<kg⋅m⁻¹⋅s⁻¹>      instead of an ambiguous spelling with more than one `/`
```

#### Unit Rules

| Operation  | Rule                                      | Example                  |
| ---------- | ----------------------------------------- | ------------------------ |
| `+`, `-`   | Units must match                          | `5<m> + 3<m>` ✓          |
| `*`, `⋅`   | Units multiply (equivalent)               | `5<m> * 3<s>` → `<m*s>`  |
| `/`, `÷`   | Units divide (equivalent)                 | `10<m> / 2<s>` → `<m/s>` |
| `^`        | Exponent must be dimensionless            | `5<m> ^ 2` → `<m²>`      |
| Comparison | Units must match, result is dimensionless | `5<m> < 10<m>` ✓         |

A power's exponent may be a compile-time integer or an exact fraction (e.g.
`1/3`, `1.0/2.0`). Fractional exponents produce fractional unit powers: `5<m> ^ (1/2)`
→ `<m^(1/2)>`. A quantity with units raised to a non-rational exponent (e.g. `0.34`
or a variable) is a compile error.

```lale
// Compile-time error: cannot add meters and seconds
var bad as f64 = 0
bad = distance + time  // ERROR
```

#### Unit Normalization

Lale normalizes units for comparison. These are considered equivalent:

- `kg*m^2/s^2` and `<kg>*<m/s>^2` (both represent Joules)
- `m*s` and `s*m` (multiplication is commutative)

Scale-1 SI derived units are recognized by name and normalize to their base
units: `N` (newton), `J` (joule), `W` (watt), `Pa` (pascal), `Hz` (hertz), `V`
(volt), `Ω` (ohm), `C` (coulomb), `F` (farad), `S` (siemens), `Wb` (weber), `T`
(tesla), `H` (henry), `lm` (lumen), `lx` (lux), `Bq` (becquerel), `Gy` (gray),
`Sv` (sievert), `kat` (katal), and `sr` (steradian, equal to `rad²`). So `J`,
`kg⋅m²/s²`, and `N⋅m` are the same quantity, and `W` equals `V⋅A`.

Display stays canonical — Lale does not auto-shorten a unit back to a derived
name (see T-033 for why). `rad` is a distinct angle dimension, not
`dimensionless`. Units with a non-1 scale factor or an offset (`L`, `Å`, `eV`,
`°C`, `deg`, …) are **not** aliased, because the unit model is dimension-only.

#### Unit Inference and No Unit Stripping (Design Decision)

When assigning a value with a unit to a variable without a declared unit, the unit is **inferred** from the right-hand side. This follows the same inference pattern as types: if the LHS doesn't declare one, the RHS provides it:

```lale
var distance as f64 in <m> = 100
var x as f64 = distance    // x has unit <m> (inferred from distance)
```

##### No Syntax to Strip Units

There is deliberately no way to remove units from a value. Once a value has a unit, it carries that unit through all assignments. This is a fundamental design choice to ensure dimensional safety.

##### Why Units Cannot Be Stripped

1. **Dimensional safety**: Units cannot be accidentally discarded in unsafe bitcasts or conversions
2. **Explicit intent**: If you need a unitless value, you must start with one—no hidden unit loss
3. **Consistency**: Follows the "no implicit conversions" philosophy throughout the language

##### Practical Consequence

You cannot use `unsafe bitcast` on dimensional values. Bit reinterpretation is only allowed on unitless values, since reinterpreting a dimensional quantity would be physically meaningless:

```lale
var distance as f64 in <m> = 100.0
unsafe bitcast distance as u64  // ❌ ERROR: cannot bitcast dimensional value

var unitless as f64 = 100.0
unsafe bitcast unitless as u64  // ✅ OK: unitless value can be reinterpreted
```

If you need a unitless value, declare it without units from the start:

```lale
var raw as f64 = 100       // unitless (no unit declared or inferred)
var calc as f64 = raw * 2  // unitless (arithmetic on unitless value)
```

##### Attaching Units to Unitless Values

Values from I/O (e.g., `parse_float`) are unitless. To attach a unit, multiply by a dimensional literal of value `1.0`:

```lale
var input as f64 = 0
input = value of parse_float(ref to userInput)  // unitless
var m as f64 in <kg> = 0 <kg>
m = input * (1.0 <kg>)                   // now has unit <kg>
```

This leverages the arithmetic rules (unitless ⋅ `<kg>` → `<kg>`) without requiring dedicated syntax. It is explicit about intent: the programmer is choosing to interpret a raw number as having physical dimensions.

#### Runtime Unit Checking

When the exponent in a power operation is a variable (not a compile-time constant), the compiler cannot determine the resulting unit statically:

```lale
var base as f64 = 5 <m>
var n as i32 = 2
var result as f64 in <m^2> = 0 <m^2>
result = base ^ n  // Unit of 'base ^ n' unknown at compile time
```

In such cases, **Lale generates runtime assertions** to verify unit compatibility. These assertions:

- Are present in **both debug and release builds** (unit safety is not optional)
- Terminate the program with a clear error if units don't match

---

### Vectors and Matrices

Lale has no separate vector or matrix types. A **rank-1 array** is a vector and
a **rank-2 rectangular array** is a matrix; the operations below are defined on
ordinary arrays (see [Array Operations](#array-operations) for the element-wise
rules).

```lale
var position as array of f64 = [1.0, 2.0, 3.0]
var velocity as array of f64 in <m/s> = [5.0, 0.0, 0.0]
var grid as 2D array of f64 = [[1.0, 2.0], [3.0, 4.0]]
```

An element count is a **value**, not part of the type: a function that takes
`array of f64` accepts any length, and the operations that need a particular
length check it while compiling when they can, and at run time otherwise.

#### Unicode Vector Notation

Lale supports the combining right arrow above (U+20D7) as a valid identifier
character, enabling the standard mathematical notation for vectors:

```lale
var F⃗ as array of f64 in <N>  = [10.0, 0.0, 0.0]
var d⃗ as array of f64 in <m>  = [2.0, 3.0, 0.0]
var τ⃗ as array of f64 in <N*m> = []
τ⃗ = d⃗ cross F⃗
var W  as f64 in <J>           = 0 <J>
W = F⃗ dot d⃗
```

#### Dot Product

(`u ⋅ v` or `u dot v`): Produces a scalar. Both operands must be rank-1 arrays
with the same numeric element type; their element counts must be equal. The
units multiply:

```lale
var force as array of f64 in <N> = [10.0, 0.0, 0.0]
var displacement as array of f64 in <m> = [2.0, 3.0, 0.0]
var work as f64 in <J> = 0 <J>
work = force ⋅ displacement     // <N⋅m> = <J>
```

Two empty arrays are valid: a sum of no terms is `0`.

#### Cross Product

(`u ⨯ v` or `u cross v`): Produces a rank-1 array of three elements,
perpendicular to both inputs. Both operands must have exactly three elements and
the same numeric element type; a length other than three is a compile error when
it is known and a run-time failure otherwise.

**Important**: The dedicated cross‑product symbol `⨯` (U+2A2F VECTOR OR CROSS
PRODUCT) is valid only in expressions, not in unit syntax (a cross product of
scalar units is meaningless). The generic multiplication sign `×` (U+00D7) and
the middle dot `·` (U+00B7) are **completely excluded from Lale**. Use `⋅`
(U+22C5 DOT OPERATOR) for the dot product and unit multiplication
(`<kg⋅m/s²>`). `*` between two rank-1 arrays is rejected (there is no "plain
multiplication" between vectors; use `dot`, `cross`, or `transpose(m) * v`).

```lale
var torque as array of f64 in <N⋅m> = []
torque = displacement ⨯ force
```

#### Scalar–Vector Multiplication

Use `*` (`s * a` or `a * s`), not `⋅`. The dot operator is reserved for the dot
product. The scalar must have the array's element type — Lale never converts
numbers implicitly.

```lale
var doubled as array of f64 = []
doubled = 2.0 * velocity
```

Scalar-to-vector _assignment_ is rejected: `var v as array of f64 = 500` is a
compile error, because there is no implicit splatting. Write the elements out.

#### Matrix Multiplication

Plain `*` between two rank-2 arrays is matrix multiplication; `m * v` multiplies
a matrix by a vector. A vector on the left is rejected (see
[Array Operations](#array-operations)).

#### Matrices: Determinant and Inverse

`determinant(m)` and `inverse(m)` are covered under
[Array Operations](#array-operations), where their square-matrix rule, optional
result, exact singularity test, and unit rule are described.

### Operators

#### Arithmetic

| Operator             | Description                                       |
| -------------------- | ------------------------------------------------- |
| `+`                  | Addition                                          |
| `-`                  | Subtraction                                       |
| `*`                  | Multiplication                                    |
| `/`, `÷`             | Division (scalars)                                |
| `⊘`                  | Hadamard division (two arrays, element-wise)      |
| `%`                  | Modulo                                            |
| `^`                  | Power (right-associative)                         |
| `²`, `³`, `⁻¹`, etc. | Power via superscript digits (`v²` means `v ^ 2`) |
| `dot`, `⋅`           | Dot product (scalars; rank-1 arrays)              |
| `cross`, `⨯`         | Cross product (two three-element arrays)          |

For integer operands, `/` truncates toward zero (`-7 / 2` is `-3`), while `%`
uses the **Euclidean remainder**, which is always non-negative. For example,
`-5 % 3` is `1` and `5 % -3` is `2`. This follows the mathematical convention
that a remainder is never negative (useful for number theory and cyclic logic).

`^` is exponentiation. With an integer base the result is an integer:
`2 ^ 3` is `8`. A negative exponent traps (the result is not an integer), and
overflow follows the checked/unchecked integer rule. With a floating-point base
the result is a floating-point value, and an integer exponent is allowed
(`x ^ 2`).

Operands are scalars, or arrays for the operations listed in
[Array Operations](#array-operations).

#### Comparison

| Operator             | Description             |
| -------------------- | ----------------------- |
| `==`                 | Equal                   |
| `!=`, `≠`            | Not equal               |
| `<`, `>`             | Less than, greater than |
| `<=`, `≤`, `>=`, `≥` | Less/greater or equal   |

`=` is assignment (a statement that produces no value), while `==` is equality
(an expression that returns `bool`). Because assignment produces no value,
`if x = 5` is a parse error rather than a silent assignment — the classic C
`=`/`==` footgun cannot occur in Lale.

#### Logical

| Operator | Description          |
| -------- | -------------------- |
| `and`    | Logical AND          |
| `or`     | Logical OR           |
| `xor`    | Logical XOR          |
| `not`    | Logical NOT (prefix) |

#### Bitwise

| Operator               | Description                  |
| ---------------------- | ---------------------------- |
| `invert`               | Bitwise NOT (prefix)         |
| `bitwise and`          | Bitwise AND (infix)          |
| `bitwise or`           | Bitwise OR (infix)           |
| `bitwise xor`          | Bitwise XOR (infix)          |
| `unsigned left shift`  | Unsigned left shift (infix)  |
| `unsigned right shift` | Unsigned right shift (infix) |
| `signed left shift`    | Signed left shift (infix)    |
| `signed right shift`   | Signed right shift (infix)   |

#### Other

| Operator | Description                                                                                       |
| -------- | ------------------------------------------------------------------------------------------------- |
| `~`      | String append — arrays use `grow` instead, and have no operator                                   |
| `?`      | Propagate optional (postfix) — returns `nothing` from enclosing function if absent                |
| `in`     | Lexicon key lookup (`key in lex`) — the assignment and removal forms are in [Lexicons](#lexicons) |
| `exists` | Lexicon membership suffix — `key in lex exists` returns `bool`                                    |

The lexicon key family (`key in lex`, `key in lex exists`, `key in lex = value`,
`remove key from lex`) is described in [Lexicons](#lexicons). In a type
annotation, `in` introduces a physical unit instead.

#### Member Access

The `.` operator is the single separator for every kind of member access:

- **Struct fields** — `p.name`, `m.value`
- **Enum variants** — `Shape.Rectangle`, `Color.red`
- **Module paths** — `use openFile from std.file_io`
- **Lexicon count** — `lex.elements` (read-only; the only member a lexicon exposes)

#### Operator Precedence (lowest to highest)

1. `or`
2. `xor`, `⊻`
3. `and`
4. `bitwise or`
5. `bitwise xor`
6. `bitwise and`
7. `==`, `!=`, `≠`
8. `<`, `>`, `<=`, `≥`, `≤`, `>=`
9. `+`, `-`
10. `*`, `/`, `%`, `÷`, `⊘`, `dot`, `⋅`, `cross`, `⨯`
11. `unsigned left shift`, `unsigned right shift`, `signed left shift`, `signed right shift`
12. `^` (right-associative), `²`, `³`, `⁻¹` (superscript powers)
13. `~` (append)
14. Unary operators (`-`, `not`, `invert`, `#type of`, `size of`, `#unit of`, `pointer to`, `ref to`, `copy of`, `value at`, `unsafe value at`, `value of`)
15. Postfix operators (`as T`, `has value`, `has no value`, `?`, and the lexicon key operator `in` — the tightest level, so `value of k in lex` groups as `value of (k in lex)` and a computed key needs its own parentheses: `(prefix ~ "lor") in lex`)

The `exists` suffix attaches to a key-in expression (`k in lex exists`).

---

### Functions

```lale
fn add(x as i32, y as i32) returns i32
    return x + y
end fn

fn greet(name as text) returns nothing
    write "Hello, {name}!"
end fn
```

A function body must contain at least one statement. The one way to declare a
function's interface without an implementation is a **function signature** (see
below), which has no body at all.

Trailing commas are allowed in parameter lists and argument lists, as in Rust
or Python:

```lale
fn add(x as i32, y as i32,) returns i32   // trailing comma in parameters
    return x + y
end fn

write add(1, 2,)                           // trailing comma in arguments
```

#### Function Overloading

Two functions may share a name when their **full signatures** differ — the
parameter types, arities, or units. The return type alone does not distinguish
overloads, and two definitions with the same signature are a compile error.

```lale
fn describe(x as i32) returns i32
    return x + 1 as i32
end fn

fn describe(x as f64) returns f64
    return x + 0.5 as f64
end fn

fn shift(x as f64 in <m>) returns f64 in <m>
    return x + 1.0 <m>
end fn

fn shift(x as f64 in <s>) returns f64 in <s>
    return x + 2.0 <s>
end fn
```

A call selects the overload by its argument types and units. Equivalent unit
spellings (`<J>` and `<kg⋅m²/s²>`) are the same signature. A call with no
matching overload is a compile error, and a call whose bare literal cannot
choose between overloads is an ambiguity error — add an explicit conversion
(`5 as i32`). `import fn` C externs are never overloaded: they keep their plain
C name.

#### Built-in `abs`

`abs(x)` returns the absolute value of a numeric scalar (any integer or
floating-point type). It preserves the argument's type and unit, and it traps on
a signed minimum (`i8::MIN` … `i64::MIN`), because the positive value cannot be
represented in the same type. A user-defined or imported function named `abs`
shadows the built-in.

When the argument is a compile-time constant, `abs` is evaluated at compile
time: a constant signed minimum is a compile error rather than a runtime trap,
and `abs` of a constant is accepted as a module-level constant initializer.

#### Parameter Passing

Every parameter is passed **by value** — there is no parameter pass mode
(LDP-0012). The argument is copied (or moved, for a temporary) into the
function's own storage. For `text`, arrays, structs, enums, and lexicons the
copy is a **deep copy** (an independent value), so the function cannot affect
the caller's data. Primitive values and `pointer` are copied cheaply.

```lale
fn process(x as u32) returns u32
    return x + 1
end fn
```

To let a function change the caller's storage, pass a **reference** instead:
declare the parameter with the reference type `ref of T` (or `readonly ref of
T` when the function only reads) and write `ref to x` at the call site. A pure
`text` or `binary` literal may be passed directly to a `readonly ref`
parameter.

```lale
fn bump(x as ref of i32) returns nothing
    var current as i32 = value at x
    value at x = current + 1 as i32    // changes the caller's variable
end fn

var n as i32 = 21
bump(ref to n)               // n is now 22
```

`copy` is a definition-site annotation on an owning parameter. It behaves
exactly like the default by-value parameter, but acknowledges the copy and
silences the compiler warning that fires when a `text`, array, struct, enum, or
lexicon parameter is copied by value at every call. For a large value that the
function only reads, prefer `readonly ref of T` — no copy, and writes through
the parameter are rejected. Every value type (except another reference or a
view) has both `ref of T` and `readonly ref of T`; there is no longer a
separate `ref` modifier. `copy` is never written at a call site.

What "copy" means, by type:

| Type                                          | Copy semantics                                                                                    |
| --------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `i8…i64`, `u8…u64`, `f16…f64`, `bool`, `char` | bitwise copy of the value (O(1))                                                                  |
| `pointer`                                     | shallow copy of the 8-byte address — see below                                                    |
| `text`                                        | deep copy — allocate a fresh buffer, copy the UTF-8 bytes, new `{ptr, bytes, chars}`; auto-freed  |
| array                                         | deep copy — allocate and copy every element (recursively for nested arrays)                       |
| struct                                        | deep copy — recursively copy every field                                                          |
| enum                                          | copy the discriminant and payload (deep-copy aggregate payload)                                   |
| lexicon                                       | deep copy — a fresh descriptor and fresh internal buffers; every key and value copied recursively |
| `T?` (optional)                               | copy the inner `T` (deep if aggregate); `nothing` copies to `nothing`                             |
| `ref of T` / `readonly ref of T`              | copy the 8-byte reference value; the origin and its payload are not copied                        |

The one exception to "deep": a `pointer` copies only the address, never the data
it points to, because the compiler cannot know what a raw `pointer` points at. A
`pointer` field inside a struct is copied the same way — just the address.

##### References as Parameters

A reference passed to a function is a **value**, like any other argument: the
callee receives its own 8-byte copy of the reference value. The type is written
`ref of T` (writable) or `readonly ref of T` (read-only). The caller creates a
reference with `ref to x` or forwards an existing reference value directly. A
reference parameter may be rebound inside the callee; that changes only the
callee's copy, not the caller's reference variable or the origin's binding.

| Declaration                          | The callee receives                 | Write through it?          | Rebind its reference variable? |
| ------------------------------------ | ----------------------------------- | -------------------------- | ------------------------------ |
| `xs as ref of array of i32`          | its own copy of the reference value | yes, through the reference | yes — the callee's copy only   |
| `xs as readonly ref of array of i32` | its own copy, read-only             | no                         | yes — the callee's copy only   |

The type is the reference described under [References](#references): passing it
copies nothing but the reference value. Callers write `ref to x`; a reference
parameter forwards directly:

```lale
fn bump(xs as ref of array of i32) returns nothing
    xs[1] = xs[1] + 1 as i32
end fn

fn bump_twice(xs as ref of array of i32) returns nothing
    bump(xs)            // forwards the reference value directly; no `ref to`
    bump(xs)
end fn

var xs as array of i32 = [1, 2, 3]
bump(ref to xs)         // xs[1] is now 2
```

`ref to x` requires an addressable storage place — a variable, a field, an
array element, a stored subobject (`m[i]`), or a forwarded reference — or a pure
`text` / `binary` literal (which yields a `readonly ref` of that type, because
its bytes are immutable static data). A call result, an array literal,
`value of …`, and any other temporary are rejected:

```lale
fn zero_first(xs as ref of array of i32) returns i32
    var first as i32 = xs[1]
    xs[1] = 0 as i32
    return first
end fn

fn make_array() returns array of i32
    return [4, 5, 6]
end fn

var xs as array of i32 = [4, 5, 6]
zero_first(ref to xs)              // ✅ xs[1] becomes 0
var scratch as array of i32 = copy of xs
zero_first(ref to scratch)         // ✅ explicit scratch copy; the write is discarded on purpose
// zero_first(make_array())        // ❌ the result is a temporary; take a reference first
```

A reference cannot point at another reference: `ref of ref of T` is rejected,
and `ref to r` where `r` is a reference variable is rejected. A writable
reference may be passed where a `readonly` reference is expected; the reverse
is rejected. Owning values and references never convert implicitly: use
`ref to x` to create a reference, or `copy of r` to obtain an owning copy from
a reference when an owning parameter is expected.

**Lexicons and references.** A lexicon uses the same reference model:
`ref of lexicon of text to T` and `readonly ref of lexicon of text to T` are
valid 1.0.0 types. A writable reference permits content mutation (insert,
overwrite, remove, including internal buffer reallocation); a `readonly`
reference permits reads, membership, and traversal only. Whole-lexicon
replacement through `value at r = other` is rejected. See [Lexicons](#lexicons)
for the full rule and for the two lexicon-specific ownership rules.

For a read-only parameter, prefer `readonly ref of T`: it documents the intent
and rejects accidental writes. A compiler-inferred read-only reference — one
the compiler deduces without being told — is deferred to 2.0.0 (see
`ARCHITECTURE.md` §5.14d).

#### Return Units

Functions can declare a return unit:

```lale
fn getVelocity() returns f64 in <m/s>
    return 9.8<m/s>
end fn
```

#### Function Signatures

Declare a function without implementation (for external linkage):

```lale
fn signature printf(format as text) returns i32
```

#### Export and Import

```lale
export fn publicFunction() returns nothing
    write "visible to other modules"
end fn
```

```lale
import unsafe decl externalCounter as i32
```

---

### Optional Types

Lale provides optional types (`T?`) for fallible operations like parsing user input.

```lale
fn parse_float(input as text) returns f64?
    if input.chars == 0
        return nothing  // absent optional
    end if
    return strtod(input.ptr, 0 as pointer)  // present optional
end fn

var val as f64? = nothing
val = parse_float("42.5")
if val has value
    write value of val   // unwrap: prints 42.5
else
    write "invalid input"
end if

if val has no value
    exit program 1
end if
```

- `T?` is a type modifier: `f64?`, `i64?`, `u64?`, `text?` (repeat the marker for nested optionals such as `text??`)
- `return nothing` in a `T?` function produces an absent optional
- `return expr` in a `T?` function produces a present optional
- `has value` / `has no value` test presence (return `bool`); `expr == nothing` and `expr != nothing` are the expression forms (either operand order)
- `value of expr` unwraps — runtime abort if absent. Like Rust's `unwrap()` on `None`, skipping the `has value` check is a programmer error that aborts the program.
- The compiler warns when `value of` is used on a variable that has no visible `has value` / `has no value` check in the same scope, catching unguarded unwraps at compile time.
- **Assignment wraps, like initialisation.** A non-optional right-hand side assigned to a `T?` target makes it present: `o = 5` on an `i32?` sets both the presence flag and the payload, exactly as `var o as i32? = 5` does. Assigning an optional value (`o = p`, `o = nothing`) stores it as it stands. This holds for a local or imported variable, a storage reference target written with `value at r = v` (including `ref of i32?`), a struct field (including a nested path such as `box.inner.value`), and an array element.
- **The `?` operator**: Propagates `nothing` upward. If the expression is absent, the enclosing function returns `nothing` immediately. At the top level, it prints an error and exits with code 1. Only valid in functions returning `T?` or at the top level.

  ```lale
  fn parse_and_double(input as text) returns f64?
      var val as f64 = parse_float(input)?  // if absent, returns nothing to caller
      return val * 2.0
  end fn

  // Top-level scripts also work:
  var val as f64 = 0
  val = parse_float(input)?
  write "{val}"
  ```

  The `?` operator is sugar for:

  ```lale
  var tmp as f64? = nothing
  tmp = parse_float(input)
  if tmp has no value
      return nothing  // (or exit 1 at top level)
  end if
  var val as f64 = 0
  val = value of tmp
  ```

  In debug mode (default), propagation prints full diagnostics via `__lale_error`. In release mode (`--release`), a brief message like `error: function 'parse_float' returned nothing` is written to stderr. This can be customised using `#if #debug`.

**Optional arrays.** A dynamic array can itself be optional: `array of T?` holds
either `nothing` or one owned array. Assigning an array literal wraps it,
`value of` unwraps, and `has value` tests presence; `xs == nothing` and
`xs != nothing` are the expression forms of the same test:

```lale
var xs as array of i32? = [1, 2, 3]
when xs has value
    var owned as array of i32 = []
    owned = value of xs
    write owned.elements
end when

xs = nothing
when xs has no value
    write "no array"
end when
write (xs == nothing)   // true
```

This is how an operation reports "no array" without a separate flag. The main
use is `grow`'s optional initialiser: a `grow` whose initialiser is `nothing` is
skipped rather than failing (see
[Resizing](#resizing-with-grow-and-shrink)).

**Nested optionals.** The optional marker may be repeated, as in `text??`, and
`has value` and `value of` work one layer at a time. This matters for a lexicon
whose value type is itself optional: reading a present key yields a present
outer optional whose payload may be `nothing`, while reading an absent key yields
an absent outer optional.

```lale
var meta as lexicon of text to text? = {"empty": nothing, "note": "hello"}

var x as text?? = "empty" in meta
when x has value
    var inner as text? = value of x    // nothing: one layer at a time
    when inner has no value
        write "stored nothing"
    end when
end when

var y as text?? = "absent" in meta
when y has no value
    write "key absent"
end when
```

### Error Stack

Lale provides a built-in error stack for collecting diagnostic messages without complicating function signatures.

```lale
read input as text
var val as f64? = nothing
val = parse_float(ref to input)
if val has no value
    add error "Invalid input"              // push a message
end if

// Pop and inspect the most recent message (also removes it)
if errors has messages
    var msg as text = ""
    msg = last error                        // pops the most recent
    warn "Problem: {msg}"
end if

// Drain all remaining messages (LIFO order) to stderr
alert error messages                       // each line: Alert + timestamp + message
```

#### Why Decouple Diagnostics from Return Types?

Without the error stack, collecting multiple validation errors would require
either threading error state through every function signature or aborting on the
first failure. The error stack lets each function contribute issues to a shared
LIFO buffer while keeping its signature clean (`returns nothing`). The caller
decides how to surface the collected messages:

```lale
// Validation: each function pushes issues onto the shared error stack

fn validate_port(port as i32) returns nothing
    if port < 0
        add error "validate_port: port {port} is negative"
        return
    end if
    if port > 65535
        add error "validate_port: port {port} exceeds maximum 65535"
    end if
end fn

fn validate_path(path as text) returns nothing
    if path.chars == 0
        add error "validate_path: path is empty"
    end if
end fn

// Collect issues and surface them all at once
fn validate_config(port as i32, path as text) returns nothing
    validate_port(port)
    validate_path(path)
    if errors has messages
        alert error messages               // drain everything to stderr
        exit program 1
    end if
end fn
```

`alert error messages` drains and prints every message (most recent first), each
formatted like a plain `alert` line — the `Alert` level token, a UTC timestamp,
and the message. It is the single drain operator; to surface messages at a
different severity, drain manually with `last error` in a loop and print with
`write`, `warn`, or `log`.

#### Semantics

- `add error expr` — evaluates `expr` (must be convertible to `text`) and pushes onto a built-in LIFO stack
- `errors has messages` — returns `bool`, true if the stack is non-empty
- `last error` — pops and returns the most recent message as `text`. Returns the literal string `"Nothing"` if the stack is empty.
- `alert error messages` — drains and prints all messages to stderr (LIFO: most recent first), each formatted like an `alert` line. Prints `"Nothing"` if the stack is empty.

Lexicon operations use this same stack: a missing-key read yields `nothing`
silently, a missing-key `remove` pushes the key-absent error, and an
insertion/replacement that cannot complete pushes the allocation-failure error.
See [Lexicons](#lexicons).

Reading is consuming: `last error` removes the message from the stack; `alert error messages` drains everything. The word `"Nothing"` is the universal sentinel for absence — you see it whenever a slot that could hold a value is empty. Operations on the error stack never fail: an empty stack is not an error, just a state you can observe and react to.

#### Safety

- The compiler warns when a `T?` value is defined but never checked with `has value` / `has no value`, catching the most common mistake: silently ignoring a fallible result.

#### Best Practices for Descriptive Messages

Include context so the message is useful even when read far from its source:

```lale
// ❌ Poor: no context
add error "invalid input"

// ✅ Good: includes the offending value and what was expected
add error "parse_float: expected a number, got '{input}'"

// ✅ Good: includes function name for traceability
add error "load_config({path}): file not found"
```

The error stack is global — a message pushed in one function is visible everywhere. Use descriptive messages to make the source obvious.

---

### Module System

Lale supports multi-file projects using the `use` statement to import symbols from other modules and the standard library.

#### Dependency Origins

Every `use` statement names an **origin** — where the module comes from — followed by a
dotted path:

- `std` — the standard library, installed with the compiler.
- `local` — a module on the filesystem, relative to the importing file.
- `hub` — a central package registry. Planned for version 2.0.

There are two import forms:

```lale
use sin, cos from local.mymath.trigonometry  // import these symbols
use all from std.math                         // import every exported symbol
```

The path maps to a file: the last segment is the file, and the preceding segments are
directories. `local.mymath.trigonometry` resolves to `mymath/trigonometry.lale`, and
`std.math` resolves to `<stdlib>/math.lale`. The origin is always explicit — a bare
`use math` (without `from …`) is an error. A path must end in a file, not a directory, and
parent directory access (`..`) is forbidden.

A runnable program is simply the `.lale` file you pass to `lale run`; there is no reserved
program filename (`main.lale` is neither required nor recommended).

#### Importing from Standard Library

Lale provides a standard library with utility functions. Import it explicitly:

```lale
use abs from std.full

var x as i32 = -10
write "Absolute value: {abs(x)}"
```

##### Design Principle

Standard library functions are imported just like user modules. Nothing is magically available—all dependencies are explicit and visible in the code. This keeps Lale programs easy to understand and auditable.

#### Importing from User Modules

```lale
// Import specific symbols
use add, subtract from local.math.lib

// Import all exported symbols
use all from local.physics.gravity

// Subdirectory navigation
use calculate from local.physics.mechanics.force
```

#### Directory Structure and Module Paths

The directory structure maps directly to module names using `.` for subdirectory navigation:

```text
project/
├── main.lale                      # Module: main
├── math/
│   └── lib.lale                  # Module: math.lib
├── physics/
│   ├── gravity.lale              # Module: physics.gravity
│   └── mechanics/
│       └── force.lale            # Module: physics.mechanics.force
```

##### Import Syntax Rules

- Use `.` to navigate into subdirectories
- Parent directory access (`..`) is forbidden for security and clarity
- All imports are relative to the importing file's directory
- Example: In `main.lale`, use `calculate from local.physics.mechanics.force` to import from `physics/mechanics/force.lale`

#### Export Symbols

Only symbols marked with `export` are visible to other modules:

```lale
// physics/gravity.lale
export var gravity_constant as f64 = 9.8

export fn calculate_weight(mass as f64) returns f64
    return mass * gravity_constant
end fn

fn internal_helper() returns nothing
    // Not exported—private to this module
end fn
```

##### Exporting to C: `export C fn`

A function can also be exported to **C** by writing `C` after `export`. The `C`
is a contextual modifier: it is meaningful only there, and `C` remains an
ordinary identifier everywhere else. Lale has two export forms because the two
audiences use different ABIs (the calling and layout rules each side expects):

| Form          | Caller    | ABI                         | `array of T` parameter? | Symbol name  |
| ------------- | --------- | --------------------------- | ----------------------- | ------------ |
| `export fn`   | Lale code | Lale ABI (array descriptor) | yes                     | mangled      |
| `export C fn` | C code    | C ABI (pointer + count)     | no                      | plain C name |

```lale
// Lale-to-Lale: an array parameter is fine, because a Lale caller knows the
// descriptor.
export fn total(xs as array of i32) returns i32
    var sum as i32 = 0
    loop var i as u64 from 1 to xs.elements
        sum = sum + xs[i]
    end loop
    return sum
end fn

// C-to-Lale: an array has no C layout, so the caller passes the data pointer and
// the count as two parameters. The C symbol is `total_c` — no parameter suffix.
export C fn total_c(data as pointer, count as u64) returns i32
    var sum as i32 = 0
    var cursor as pointer = data
    loop var i as u64 from 1 to count
        var value as i32 = unsafe value at cursor unsafe bitcast
        sum = sum + value
        cursor = cursor + 4
    end loop
    return sum
end fn
```

**Which types may cross.** The declaration _is_ the C signature — there is no
marshalling layer — so every parameter and the return must have a C layout on its
own:

| Allowed                                                                                                       | Rejected                                                                                                                                                                 |
| ------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `i8`…`i64`, `u8`…`u64`, `f32`, `f64`, `byte`, `bool`, `pointer`                                               | `array of T` (pass `ptr` + count), `text` / `binary` (pass `ptr` + length), `lexicon of …` (no C layout or serialisation format), `T?`, enums, references, `f16`, `char` |
| a `type` whose fields are all allowed and which is not recursive, including `inline array of T of n elements` | a `type` with an owning field (`array of T`, `text`, `binary`, `lexicon of …`, …)                                                                                        |

A `type` with `inline` fields has a byte-for-byte C-compatible layout, but only
when its field types and the C declaration agree — the compiler checks the Lale
side, not the foreign header.

**A C export is not a Lale export.** `export C fn` belongs to the C name space
only: another Lale module cannot `use` it, and C has one flat name space, so its
plain name must be unique across the whole program. Add a small `export fn`
wrapper when Lale callers need the same function. A function may still be called
by name from inside its own module, which is how the export is tested before a
native backend exists.

```lale
// ❌ compile error: an `array of T` has no C layout
export C fn bad(xs as array of i32) returns i32
    ...
end fn
```

#### Module Execution Model

##### Global Variable Initializers

Module-level `var` initializers for scalars, `text`, `binary`, and arrays must fold to
compile-time constants (a literal, or an expression over other constants). A
non-constant initializer such as `var x = read()` is a compile error. The reason is
the C/C++ "static initialization order fiasco": a global is shared across modules by
reference, its initializer runs once at module-load time in dependency order (not
source order), so a runtime initializer that reads another global would depend on an
invisible initialization order. Restricting initializers to constants eliminates that
ordering by construction.

The compiler emits static data for the forms it can fold: scalars, `text`,
`binary`, arrays (including seed copies and enum-variant arrays), a present or
absent optional, and a read out of one of those. A struct, enum, or pointer
initializer is accepted, but it is not yet guaranteed to be static.

A folded initializer performs **no allocation at module load**: the whole value
— the descriptor and every element payload — is part of the program's static
data. Module load only makes it visible; it does not build it at run time. That
is why the initializer must be a constant rather than a runtime expression.

**Module-level lexicons are not folded into static data.** A lexicon global
follows the same compile-time-constant initializer rule as other globals — a
literal or an expression over constants — but the compiler always builds its
normal runtime representation instead: a 56-byte descriptor plus its entry and
index buffers. The construction runs once at module load, in dependency order,
before top-level code runs. If an allocation during that build fails, the
runtime emits a diagnostic and aborts before top-level code runs; no partially
initialised global becomes observable, and the failure does not continue through
the error stack (module load precedes the top-level code that would consume it).
`unsafe decl` is not permitted for a lexicon; declare an empty one with `{}`.

Bitwise operators, shifts, `invert`, floating-point power, and text
concatenation with `~` fold like arithmetic. A declaration also supplies the
operand type, so nested bare-literal arithmetic such as `(5 + 5) * 2` folds.

A **read** out of a constant is a constant too: an element (`xs[2]`, `m[2][1]`),
a row (`m[2]`), a struct field of an element (`pts[2].x`), `size of` (a text
literal's bytes, a constant text's bytes, an array's `count × element size`, or
any other typed value's storage size — a struct, enum, or optional included),
and `value of` over a _present_ optional whose payload is foldable — a scalar,
`text`, `binary`, an array, or a struct/enum. The read folds only while the
array is never reassigned, resized (`grow` / `shrink`), element-written, aliased
(`ref to`, `pointer to`, or reading `.ptr`), or
exported anywhere in the module — a write in a function declared later still
counts, so the check is made at the end of the module. `value of` over an
_absent_ optional is never folded: the program would abort at that point.

A constant array may also seed another: `var copy as array of i32 = seed` copies
`seed`'s static payload under the same no-mutation rule. An array of enum
variants is a constant too, and a uniform fill of a variant works: `of 10
elements filled with Point` or `[Point as Shape, Circle(2.0) as Shape]`.

Two forms that are constant in principle are still rejected, because the
runtime does not compute them the way a fold would:

- an **integer** `^` — the interpreter converts the operands to floating point
  but keeps the integer result type, so a folded integer would disagree with the
  program;
- a member read rooted at a **struct or enum global** that is not an element of
  a constant array (a struct global's initializer is not required to be a
  constant, so its fields are runtime facts).

Use top-level code for those.

A declaration nested in top-level control flow (`if`, `when`, `match`, `switch`,
`loop`) is not one of these globals: it runs in source order inside the entry
point, so it may compute a per-iteration value (`loop … var vel = v * i …`). It
is still stored in a module global, but no other module's constant initializer
can read it, because a non-constant global is not a constant seed.

If you need runtime values, write the initialization explicitly as top-level code (which
runs in source order) or in the entry point:

```lale
// physics/gravity.lale
export var gravity_constant as f64 = 9.8        // constant — fine

// ❌ non-constant initializer:
// export var gravity as f64 = read_environment()

// ✅ top-level code instead:
export var gravity as f64 = 0                   // constant placeholder
gravity = read_environment()                     // runs in source order at load time
```

##### Imported Variables Are Shared by Reference

An imported `var` is the **same storage** as the exported variable it names — not a
copy. The importing module may read and write it, and writes are visible to the
exporting module (C's `extern int foo`, not `extern const int foo`):

```lale
// config.lale
export var retries as u32 = 3

// main.lale
use retries from local.config
retries = 5          // writes the shared storage; config.lale sees 5
write retries        // prints 5
```

The same is true of an exported lexicon: an imported lexicon is the same
storage, so mutations through the import — including through a
reference-typed parameter — are visible to the exporting module.

#### Import Rules and Constraints

##### Import Statement Location

- All `use` statements must be at the beginning of the file, before other code
- Compiler issues a warning if `use` statements appear after non-use code
- This improves readability and makes dependencies immediately visible

##### Circular Imports

- Circular imports are forbidden (compile-time error)
- The compiler enforces a directed acyclic graph (DAG) of module dependencies
- If two modules need shared functionality, extract it into a third module:

```lale
// common/shared.lale
export fn helper() returns nothing
    // shared implementation
end fn

// module_a.lale
use helper from local.common.shared

// module_b.lale
use helper from local.common.shared
// Both modules can now share functionality without circular dependency
```

#### C Foreign Function Interface (FFI)

Lale enables calling C library functions directly using the `import` keyword. This is essential for:

- Wrapping standard C libraries (math, memory, file I/O)
- Interfacing with system APIs
- Building embedded applications with C dependencies
- Creating no-std environments with custom implementations

##### Importing C Function Signatures

Declare external C functions using `import fn signature`:

```lale
// Math library
import fn signature sqrt(x as f64) returns f64
import fn signature sin(x as f64) returns f64
import fn signature pow(base as f64, exp as f64) returns f64

// Memory operations
import fn signature malloc(size as i64) returns pointer
import fn signature free(ptr as pointer) returns nothing

// File I/O
import fn signature open(path as pointer, flags as i32) returns i32
import fn signature read(fd as i32, buf as pointer, count as i64) returns i64
import fn signature close(fd as i32) returns i32
```

##### Syscalls Are FFI, Not a Keyword

Lale has no dedicated `syscall` keyword — and neither does C. In C, `syscall()`
is a library function from `<unistd.h>`, not a language construct. Lale reaches
the operating system the same way: through `import fn signature` declarations
and the standard-library wrappers that bind them (for example
`file_io_posix.lale` imports POSIX `open`/`read`/`write`/`lseek`/`close`).

If a raw syscall escape hatch is ever needed for a syscall without a wrapper,
it would be exposed as a standard-library `import fn` (mirroring C's
`syscall(number, ...)` function) — not as a keyword — and gated behind Lale's
platform layer, since it is inherently non-portable.

##### Type Mapping: Lale ↔ C

When calling C functions, Lale types map directly to C types:

| Lale Type | C Type     | Notes                   |
| --------- | ---------- | ----------------------- |
| `i8`      | `int8_t`   | Signed 8-bit integer    |
| `i16`     | `int16_t`  | Signed 16-bit integer   |
| `i32`     | `int32_t`  | Signed 32-bit integer   |
| `i64`     | `int64_t`  | Signed 64-bit integer   |
| `u8`      | `uint8_t`  | Unsigned 8-bit integer  |
| `u16`     | `uint16_t` | Unsigned 16-bit integer |
| `u32`     | `uint32_t` | Unsigned 32-bit integer |
| `u64`     | `uint64_t` | Unsigned 64-bit integer |
| `f32`     | `float`    | 32-bit floating point   |
| `f64`     | `double`   | 64-bit floating point   |
| `byte`    | `uint8_t`  | Raw octet               |
| `bool`    | `_Bool`    | 1 byte, `0` or `1`      |
| `pointer` | `void*`    | Raw untyped pointer     |

Two scalar types have **no** C mapping and are rejected at the boundary rather
than guessed: `f16` (no portable C type — use `f32` or `f64`) and `char` (a Lale
`char` is a Unicode scalar value stored as `u32`, not C `char`). The same table
applies in the reverse direction for `export C fn` parameters and returns.

`binary` is marshaled at the FFI boundary like `text`: pass `buf.ptr` (a `void*`)
and `buf.bytes` (a `size_t`), or `buf.ptr` alone when a raw byte buffer is expected.
A `binary` has no C representation of its own.

`lexicon of …` has no C layout and Lale 1.0.0 defines no serialisation format for
it. It is rejected as a parameter or return type of both `import fn signature`
and `export C fn` — including when nested inside a struct, enum, optional, or
array. To hand lexicon data to C, walk it in Lale with the insertion-order
traversal (`loop over lex with key and value`), build whatever representation
the C interface expects (a binary record, a pointer plus count, or another
encoding), and pass that explicitly. The encoding is a library concern, not part
of the built-in type's contract.

A reference type (`ref of T` / `readonly ref of T`) likewise has no C
representation and is rejected as an `import fn signature` or `export C fn`
parameter (and inside a carrying aggregate). Pass a `pointer` plus the needed
counts instead. The `import fn signature` return contracts `returns ref of …`
and `returns readonly ref of …` are the exception: they construct a Lale
reference value from a bare foreign pointer (see
[Returning Arrays, Text, and Binary from C](#returning-arrays-text-and-binary-from-c)).

**Important**: Lale `text` values are null‑terminated: the byte at `ptr[bytes]` is always `\0`. This means `s.ptr` can be passed directly to C functions expecting `const char*`. The `bytes` field carries the byte count — Lale code never scans for the terminator. A bare `char*` from C is not a Lale `text`. If you know its **byte** length, `__lale_construct_text_in_place(ptr, bytes)` wraps it (it checks the terminator and counts the code points). If you know the **code-point** count, use the `text(ptr, bytes, chars)` constructor, or declare an FFI return contract (below) and let the compiler build the value.

##### Returning Arrays, Text, and Binary from C

A C function that returns a buffer hands back a bare pointer. Lale also needs the
count, so the declaration binds the result's count to one of its parameters. An
**extent** is the name of a `u64` parameter whose runtime value becomes the
count.

```lale
// C: const int32_t *lib_ints(size_t n);   // library-owned; the library retains it
import fn signature lib_ints(n as u64) returns copy array of i32 of n elements

var xs as array of i32 = []
xs = lib_ints(5 as u64)   // Lale owns an independent copy
write xs.elements          // 5
```

There are two ownership modes:

| Mode                   | Lale value                                   | Who frees the buffer                        |
| ---------------------- | -------------------------------------------- | ------------------------------------------- |
| `ref` / `readonly ref` | a non-owning reference (`ref of array of T`) | the program, with the library's deallocator |
| `copy`                 | an owning `array of T` / `text` / `binary`   | Lale, at scope exit                         |

Use `copy` for a **getter that keeps the original** — the library still owns that
buffer, so Lale must not free it, and neither must the program. Use `ref` for a
**library-allocated** buffer: the value describes the buffer without owning it,
and the program releases the original through the library's own function.
`readonly ref` only promises that _your_ Lale code will not write through the
reference; it cannot stop the C side (or another alias, or another thread) from
changing the buffer.

```lale
// C: int32_t *lib_alloc_ints(size_t n);   // library-allocated
import fn signature lib_alloc_ints(n as u64) returns ref of array of i32 of n elements
import fn signature lib_free(p as pointer) returns nothing

fn use_library_buffer() returns nothing
    var ys as ref of array of i32 = lib_alloc_ints(5 as u64)
    lib_free(ys.ptr)   // ✅ the library's deallocator — never free(ys.ptr)
end fn

use_library_buffer()
```

Rectangular results name one extent per dimension, outermost first:

```lale
// C: const double *lib_matrix(size_t rows, size_t cols);
import fn signature lib_matrix(rows as u64, cols as u64) \
    returns readonly ref of 2D array of f64 of rows by cols elements
```

`text` and `binary` results use `of n chars` and `of n bytes`. A `text` result is
scanned to the declared code-point count and must have a NUL terminator there;
the scan does **no** UTF‑8 validation, so a short or hostile buffer is read past
its end before the failure fires. **Only bind trusted strings as `text`.** For
untrusted or unverified data, use `binary of n bytes`: it copies exactly the
declared bytes and has no terminator rule.

**Zero results.** A non-empty result with a null pointer is a runtime contract
violation — the program stops with a clear error instead of reading through null.
`(NULL, 0)` is a valid empty result. A zero-count rank‑1 `ref` keeps the returned
pointer verbatim, so you can still pass `x.ptr` to the library's deallocator; a
rectangular empty result (any extent zero) reports a null pointer even if the
library returned a stray one, and Lale never frees that stray allocation. An
empty `text` (`0 chars`) is built without reading the buffer.

**Units.** `xs.elements` carries unit `<elements>`, and `.bytes` carries
`<bytes>`. Passing such a value to a **unitless** foreign parameter is a warning,
because the C side cannot check a unit. To make it a checked contract, declare
the unit in the import signature:

```lale
import fn signature c_sum(data as pointer, count as u64 in <elements>) returns i32

var xs as array of i32 = [10, 20, 30]
write c_sum(xs.ptr, xs.elements)   // now checked
```

There is **no marshalling layer**: the programmer passes each foreign parameter
explicitly (`xs.ptr` and `xs.elements`, or `t.ptr` and `t.bytes`). Passing the
array itself where two parameters are declared is an ordinary arity error.

##### Standard Library Pattern: Wrapping C Functions

The recommended approach is to wrap C functions with type-safe Lale wrappers:

```lale
// stdlib/core.lale
import fn signature sqrt(x as f64) returns f64
import fn signature pow(base as f64, exp as f64) returns f64

export fn safe_sqrt(x as f64) returns f64
    if x < 0.0
        alert "sqrt of negative number"
        exit program 1
    end if
    return sqrt(x)
end fn

export fn power(base as f64, exp as f64) returns f64
    return pow(base, exp)
end fn
```

User code can then safely use the wrappers:

```lale
use safe_sqrt, power from std.core

fn calculate() returns f64
    var result as f64 = safe_sqrt(16.0)
    var squared as f64 = power(result, 2.0)
    return squared
end fn
```

##### Limitations

1. **Variadic functions** — Functions with variable argument lists are not supported
2. **Function pointers** — Named Lale functions and `import fn signature` externs can be
   addressed with `pointer to` and called through `call`. Callback-taking C APIs need a
   trampoline in the AOT backend; the interpreter emulates only a fixed allowlist and
   rejects other callback-taking externs explicitly.
3. **Type safety** — C function correctness is the programmer's responsibility; Lale cannot verify C types at compile time

##### No Hidden Dependencies

Unlike many languages, all C dependencies in Lale are **explicit**:

- Every `import fn signature` is visible in your code
- You see exactly which C libraries you depend on
- In no-std environments, you can provide custom implementations of any hook
- The runtime hooks (`write`, `read`, `open`, `close`, `lseek`, `malloc`, `free`, `pow`, `puts`, `strtod`, `strtol`, `strtoul`, `clock_gettime`, `__lale_exit`, `__lale_malloc_u64`, `__lale_free_pointer`, `__lale_read_line`, `__lale_timestamp`, `__lale_log_level`, `__lale_text_scan_bytes`) are user-replaceable; the authoritative set is `doc/ABI_SPECIFICATION.md`

---

### Control Flow

Lale gives you four ways to make decisions. Each has a clear job, so your code is
easy to read and hard to get wrong.

| You want to…                           | Use                           | Arms                      |
| -------------------------------------- | ----------------------------- | ------------------------- |
| Choose between exactly two paths       | `if` / `else`                 | `else` required           |
| Do something only when true            | `when`                        | No `else`                 |
| Find the first condition that is true  | `match` / `when` / `else`     | Evaluated top to bottom   |
| Compare a value against specific cases | `switch` / `case` / `default` | Pattern or equality match |

Two helper words — **`move on`** and **`missing code`** — let you tell the compiler
"I know about this path" when there's nothing to do yet.

`else if` is removed and produces a compiler error. Use `match` or `switch` instead, which are never ambiguous.

#### Definite Assignment

A `var` defined inside a branch is usable after the construct only if it is
defined on **every path** with the **same type and unit**. Otherwise the compiler
rejects the use — it never silently reads an uninitialized value (zero).

```lale
if 2 as i8 == 3 as i8
    var yyy as i8 = 7
else
    move on
end if
debug yyy   // ERROR: 'yyy' is only defined in some branches
```

Define it in every branch and it joins into a single variable:

```lale
if flag
    var yyy as i8 = 7
else
    var yyy as i8 = 8
end if
debug yyy   // OK: 7 or 8
```

The same rule applies to `when`, `match`, `switch`, and `loop` bodies. A `when`
(or loop) body may not run, so a `var` there is never definitely assigned after
it; a `match`/`switch` must define the variable in every arm (and `else`/`default`).
The loop **header** variable (e.g. `i` in `loop var i as i32 …`) stays accessible
after the loop. The two variables of a lexicon traversal
(`loop over lex with key and value`) follow the same rule: they are initialised
in every executing iteration, but after `end loop` they are usable only when the
compiler can prove the traversed lexicon contains at least one entry at the
traversal point (see [Lexicons](#lexicons) → Traversal).

#### If / Else — Two-Sided Choice

When you use `if`, you are making a choice with exactly two sides. The compiler
**requires** you to handle both.

```lale
if week_day == "Sunday"
    write "It's my day off!"
else
    write "Time to get to work."
end if
```

##### No Empty Blocks

An `if` body and an `else` body must each contain at least one statement. Writing
a branch with nothing between the condition and `end if` (or between `else` and
`end if`) is a parser error:

```lale
if week_day == "Sunday"
    write "It's my day off!"
else   // ERROR: empty else body
end if
```

Use `move on` when you genuinely have nothing to do in a branch:

```lale
if user_name == "Admin"
    write "Special admin menu loaded."
else
    move on   // Normal users don't need a special message.
end if
```

Use `missing code` when the path is not yet implemented:

```lale
if button_clicked == "Settings"
    open_settings_menu()
else
    missing code  // Haven't built the other menus yet!
end if
```

#### When — One-Sided Action

Sometimes there is no second side. You just want to do something **if** a condition
is true. If it's not, the program moves on.

```lale
// A guard — bail out on bad input
when buffer is null
    exit program 2
end when

// A side task — the rest of the program doesn't depend on this
when battery_level < 10
    write "Warning: Please plug in your charger!"
end when
```

`when` has no `else`. There is no "No" side. Trying to add `else` or `else if` is
a parser error. Like `if`, a `when` body must contain at least one statement — an
empty `when` is also a parser error. Use `move on` or `missing code` to write an
explicit no-op.

#### Match / When — First Condition That Matches

When you have several ordered conditions and want the first matching condition to
run, use `match`. Your program checks each `when` **in order** and runs the body
of the first one whose condition is true. `else` catches anything not matched.

Once a `when` arm runs, the program jumps to `end match` — the remaining arms are
not checked, even if they would also be true.

```lale
match
    when grade >= 90:
        write "You got an A!"
    when grade >= 80:
        write "You got a B!"
    when grade >= 70:
        write "You got a C!"
    else:
        write "Keep practicing!"
end match
```

A `match` must contain at least one arm, and every arm body must contain at
least one statement — an empty arm or an empty `match` is a parser error. Use
`move on` or `missing code` to write an explicit no-op arm.

##### Why Remove `else if`?

In most languages, nested `if` statements create a dangling-else problem. `else if`
syntax hides this nesting and makes the structure harder to see:

```lale
if grade >= 90
    if attendance >= 80
        write "Honors A"
else
    write "A"          // Does this belong to the first if, or the second?
end if
end if
```

A beginner sees `else` and might think it pairs with `if grade >= 90` (the outer
one). The compiler pairs it with `if attendance >= 80` (the nearest one). This is
a reading mistake that even experienced programmers make.

Lale replaces `else if` chains with `match`. Every arm is at the same level —
there is no nesting, so there is nothing to misread:

```lale
match
    when grade >= 90 and attendance >= 80:
        write "Honors A"
    when grade >= 90:
        write "A"
    else:
        write "Keep practicing!"
end match
```

The structure is flat, the order is explicit, and the reader never has to guess.

The `else` at the end catches everything that didn't match. You can use `move on`
or `missing code` there too:

```lale
match
    when code == 200:
        process_ok()
    when code == 301:
        follow_redirect()
    else:
        missing code   // other status codes not handled yet
end match
```

#### Switch / Case — Comparing a Value

When you have one value and want to compare it against several specific cases,
use `switch`. This is the right tool for enums and equality checks.

```lale
switch color
    case Red:
        write "Stop!"
    case Yellow:
        write "Slow down!"
    case Green:
        write "Go!"
    // No default — all variants of Color are handled.
    // Adding default here would be unreachable code.
end switch
```

A `switch` must contain at least one `case` or `default` — an empty `switch` is
a parser error.

When you don't handle every possible case, use `default` to catch the rest:

```lale
switch parse_result
    case Ok(document):
        render(document)
    case Warning(msg):
        move on            // warnings are non-fatal
    default:
        // Error variants and any future additions land here
        missing code       // error recovery not yet implemented
end switch
```

When the value is an **open type** — a type whose value space the compiler
cannot enumerate (strings, integers, floats, chars) — `default` is required
because the compiler cannot know every possible value:

```lale
switch day_of_week
    case "Saturday":
        write "Weekend!"
    case "Sunday":
        write "Weekend!"
    default:
        write "School day."
end switch
```

Each `case` matches the value against a specific pattern or literal. `default`
catches anything not matched. Once a case runs, the program jumps to `end switch` —
the remaining cases are not checked.

##### Patterns

Bind variant fields to variables:

```lale
switch p
    case Pair(left, right): write "{left}, {right}"
end switch
```

A trailing comma is allowed in a variant pattern's field list:

```lale
switch shape
    case Rectangle(w, h,): write w
end switch
```

Use `_` to skip a field you don't need:

```lale
switch shape
    case Circle(_): write "got a circle"
    case Rectangle(w, _): write "width: {w}"
    case Point: write "point"
end switch
```

##### Exhaustiveness

`switch` must be exhaustive.

For enums, the compiler knows all possible variants. If you handle every one
of them, `default` is not needed and would be unreachable. If you skip some,
`default` catches the rest.

| All variants covered | `default` present | Result                       |
| -------------------- | ----------------- | ---------------------------- |
| Yes                  | No                | \u2705                       |
| Some                 | Yes               | \u2705                       |
| Yes                  | Yes               | \u274c unreachable `default` |
| No                   | No                | \u274c missing variants      |
| No variants          | Yes               | \u274c no-op                 |

Use `default` as a catch-all for remaining variants:

```lale
switch shape
    case Circle(r): write "radius: {r}"
    default: write "not a circle"
end switch
```

For **open types** — strings, integers, floats, chars — `default` is required
because the compiler cannot list every possible value.

`bool` is a **closed type**: it has exactly two values, `true` and `false`.
When both are covered, the switch is exhaustive and `default` is neither
required nor allowed:

```lale
switch flag
    case true: write "yes"
    case false: write "no"
end switch
```

Adding `default` when both `true` and `false` are already covered is a compile
error (unreachable code), just like adding `default` to a fully-covered enum.

##### Variables After `end switch`

A variable bound in every arm with the same type can be
used after the switch — like a loop variable:

```lale
switch shape
    case Square(a): write "a = {a}"
    case Rectangle(a, b):
        write "a = {a}, b = {b}"
end switch
write "a = {a}"      // ✅ a is bound in both arms with type f64
write "b = {b}"      // ❌ b is only in Rectangle
```

If a variable has different types across arms, it is usable inside the arms but not after
`end switch`:

```lale
switch shape
    case Square(a): write "{a}"          // a: f64
    case Rectangle(a, b): write "{a}"    // a: i32, b: f64
end switch
// a not accessible here — type differs (f64 vs i32)
```

#### Loops

##### Counted Loop

```lale
loop var i as u32 from 0 to 10
    write i
end loop
```

Add a `step` to advance by more than 1 each iteration:

```lale
loop var i as u32 from 0 to 10 step 2
    write i
end loop
```

##### Loop with Entry Condition

The condition after `when` is checked **once** before entering the loop. It is not re-evaluated each iteration:

```lale
loop when should_run
    // body runs only after the one-time entry check passes
    process()
end loop
```

For a loop that re-checks the condition each iteration (like a C `while`), combine entry and exit conditions:

```lale
loop when running
    process()
end loop when not running
```

##### Loop with Exit Condition

```lale
loop
    process()
end loop when shouldContinue
```

##### Infinite Loop

```lale
loop
    move on   // runs forever until exit loop
end loop
```

A loop body must contain at least one statement — an empty `loop` is a parser
error. Use `move on` or `missing code` to write an explicit no-op.

##### Traversing a Lexicon

`loop over` visits a lexicon's entries in insertion order and binds both the key
and the value:

```lale
var abbreviations as lexicon of text to text = {"IETF": "Internet Engineering Task Force", "QoS": "Quality of Service"}

loop over abbreviations with key and meaning
    write "{key}: {meaning}"
end loop
```

The two loop variables are named freely, in fixed order: key first, value second.
Their types (and the value's unit) are inferred from the lexicon; no annotation
is written or allowed in the header. They are ordinary variables with fresh
values each iteration, and after `end loop` they follow the definite-assignment
rule described in [Lexicons](#lexicons) → Traversal. `exit loop` and `rewind`
work as in any other loop.

#### Loop Control

```lale
loop
    exit loop   // exit the loop
end loop
```

```lale
loop
    rewind      // continue to next iteration
end loop
```

`rewind` is Lale's "continue to the next iteration" statement. It skips the rest
of the current pass and re-enters the loop header: a range loop advances its
counter and re-checks its condition as usual. It does not jump to an arbitrary
already-executed line — the loop's own step and exit condition still run.

```lale
exit program 0   // exit the program with code
```

#### Assertions

The `assert` statement checks a condition at runtime. If the condition is false, the program prints the assertion text, source location, and exits with code 1. In release mode (`--release`), asserts are disabled and generate no code:

```lale
read divisor_input as text
var divisor as i32 = 0
divisor = value of parse_int(ref to divisor_input)
assert divisor != 0      // aborts if zero, ignored in release builds
```

##### Error Output

When an assertion fails, the compiler emits:

```text
Assertion failed: divisor != 0
  at examples/program.lale:12:5
```

#### Testing (`test suite` / `test case`)

Lale has a built-in test framework: named test suites containing named test
cases, written inline at the end of a source file. Run them with
`lale test file.lale`; `lale run` skips them.

```lale
test suite MatrixTests
    var tolerance as f64 = 1.0e-6

    fn nearly_equal(a as f64, b as f64) returns bool
        return (a - b) < tolerance
    end fn

    test case multiplication
        var a as f64 = 2.0
        var b as f64 = 3.0
        assert a * b == 6.0
    end test case

    test case nearly_equal_check
        assert nearly_equal(1.0, 1.0 + tolerance)
    end test case
end test suite
```

Rules:

- **Names are identifiers** — `test suite MatrixTests`, `test case
multiplication` (no quotes). Underscores are allowed.
- **Placement** — a test suite must be the last top-level statement; nothing may
  follow it. A suite needs at least one test case; suites and cases cannot be
  nested. A test case body must contain at least one statement, and an empty
  suite is a parser error.
- **Duplicate names** — duplicate suite names, and duplicate case names within a
  suite, are compile errors.
- **Scope** — Lale has two scopes, **global** and **function-local**. A test
  suite reuses that model instead of adding a third one: while `lale test` runs
  a suite, its suite-level `var` and `fn` declarations are that suite's _global_
  scope, and each `test case` is a _function_. Variables declared in a case are
  case-local: they are invisible to other cases and to the rest of the file.
  A suite may declare `var` and `fn` **before its first `test case`**; those
  declarations are visible to every case of that suite and to the suite's own
  functions. `fn`, `type`, `enum`, and `use` definitions are not allowed inside
  a case body.
- **Suite isolation** — each test suite is a separate namespace. Its suite-level
  variables and functions are invisible to other suites and to non-test code, so
  two suites may declare the same variable or function names without colliding,
  and a suite cannot call another suite's function. Module-level **variables**
  are invisible inside a suite too: reading or writing one is an
  `Undefined variable` / `Assignment to undefined variable` error. Module-level
  **functions** remain callable. Shared mutable state belongs in suite-level
  variables, which a case may read and write — execution order is then an
  explicit suite-author choice, exactly as global state is for regular
  functions.
- **No auto-run fixtures** — `setup`/`teardown` are just a naming convention, not
  keywords: there are no automatically invoked hooks. Each case calls its
  fixtures explicitly, matching Lale's "everything is explicit" spirit.
- **Comments** — comment lines (and `///` docs) directly before a `test case`
  attach to that case; a standalone comment between cases (or before
  `end test suite`) is preserved as its own node. This is the same
  comment-attachment rule that applies to every statement.

| Mode        | Top-level code (`write`, `loop`, …) | `test suite` bodies | `assert` inside a case    |
| ----------- | ----------------------------------- | ------------------- | ------------------------- |
| `lale run`  | Executes                            | Skipped             | Aborts on failure         |
| `lale test` | Skipped                             | Executes            | Reports `Fail`, continues |

Output is per case: `Pass: <suite> / <case>` or `Fail: <suite> / <case>`
(written to stderr). The exit code is 0 if all cases pass, non-zero if any fail.

**Filtering (`--filter`)**: `lale test --filter <pattern>` runs only matching
suites/cases. The flag is repeatable — `--filter A --filter B` runs cases
matching any of the patterns. A pattern containing `/` (the same separator as
the `Pass: suite / case` output, e.g. `Math/Subtraction`) matches a substring
of the full `suite/case` path; any other pattern matches a substring of the
suite name or the case name. Non-matching cases are still fully validated by
semantic analysis — only execution is skipped — so a filtered run cannot hide
compile errors. If nothing matches, the run exits 0 without executing any case.

**Heap leaks fail the run**: in test mode, any heap allocation that is never
released (an `allocate` without a matching `release`/`on exit release`)
produces a `HEAP LEAK` report and makes the run exit non-zero, so the test
framework can be trusted as a leak detector. `lale run` reports leaks the same
way in debug mode (without `--release`) but does not change the exit code.

#### Move On and Missing Code

Both `move on` and `missing code` work anywhere a no-op or placeholder is needed.
In release builds they generate no instructions. The difference is for the
programmer and for tooling:

| Statement      | Meaning                         | How to find it later               |
| -------------- | ------------------------------- | ---------------------------------- |
| `move on`      | "I decided: nothing to do here" | Code review                        |
| `missing code` | "A gap I will implement later"  | `grep 'missing code'`, IDE markers |

##### Enforcement

- **Debug mode:** `missing code` prints a warning at runtime and continues.
- **Release mode** (`--release`): the compiler **refuses to finish** if any
  `missing code` remains.

---

### Strings and Embedded Values

Lale strings support embedded values using `{...}` syntax:

```lale
var name as text = "Alice"
var age as i32 = 30

write "Hello, {name}! You are {age} years old."
write "Next year: {age + 1}"

// Compiler constants also work in embedded values
write "Built with Lale {#compiler_version}"
write "Code from {#source_file} at line {#source_line}"
write "Function: {#function_name}"
```

Any expression can be embedded, including:

- Variables: `{name}`
- Arithmetic: `{x + y}` or `{price * 1.1}`
- Function calls: `{func(arg)}`
- Compiler constants: `{#compiler_version}`, `{#source_line}`, etc.

#### Triple-quoted strings

Triple-quoted strings (`"""…"""`) span multiple lines and may contain
unescaped quotes. They support the same embedded expressions as regular strings:

```lale
fn print_report(date as text, count as i32, error_count as i32) returns nothing
    var report as text = """
Report for {date}
   Items processed: {count}
   Errors encountered: {error_count}
"""
    write report
end fn
```

A triple-quoted string is an ordinary string expression — it can be passed to
functions, returned, concatenated with `~`, or written directly.

#### Float Formatting

When a floating-point value is written or embedded, Lale formats it using
the mainstream convention:

- Plain decimal for everyday magnitudes
- Scientific notation for very large or very small values
- Trailing zeros are stripped

```lale
var whole as f64 = 21.0
var half as f64 = 0.5
var pi as f64 = 3.14
var small as f64 = 0.0001

write whole   // 21
write half    // 0.5
write pi      // 3.14
write small   // 0.0001
```

The boundary between plain and scientific notation is a decimal exponent of
16: magnitudes from `1e-4` (inclusive) up to `1e16` (exclusive) print as
plain decimal, anything outside that range uses scientific notation (for
example `1e20`).

> **Precision:** Float conversion uses shortest round-trip formatting (the
> Ryu algorithm): each value prints with the fewest digits that still
> parse back to the exact same `f64`. For example, `3.14159` prints as
> `3.14159`, never as `3.14158999999999`.

#### Output Formatting

`as text` converts a value to `text` in any expression position:

```lale
var n as i32 = 42
var label as text = "value=" ~ (n as text)
write "{n as text} units"
```

A `format` clause customizes the representation. It follows the value (or its
`as text` conversion), and its modifiers are separated by commas:

```lale
write "{price format width 10, places 2, sign plus}"
write "{code format hexadecimal, width 8, padding zeros}"
write message format width 40, left
write "{msg as text format limit 20}"
```

The clause applies to the value on its left. Formatting is allowed on the
top-level value of a `write`, `write inline`, or `debug` statement and of a
string slot. Anywhere else, use `as text` on a parenthesised expression. The
clause binds after the whole postfix chain (`x.field`, `xs[i]`, `as`, ...), so
`a + b as text format width 6` means `a + ((b as text) format width 6)`; to
format the sum, write `(a + b) as text format width 6`. The compiler reports a
targeted hint when it detects this common mistake.

##### Modifiers

| Modifier                   | Meaning                                                            |
| -------------------------- | ------------------------------------------------------------------ |
| `decimal`                  | Base-10 integer or fixed-point float                               |
| `hexadecimal`              | Base-16 integer, uppercase, no prefix                              |
| `octal`                    | Base-8 integer, no prefix                                          |
| `binary`                   | Base-2 integer (note: a `binary` _va_ue_ p_ints hexadecimal)       |
| `scientific`               | Mantissa plus `e` and a signed, at-least-two-digit exponent        |
| `width N`                  | Minimum field width in characters                                  |
| `left`, `right`, `center`  | Override the default alignment                                     |
| `padding zeros` / `spaces` | Character used for width padding (zeros require right alignment)   |
| `sign plus` / `sign space` | Explicit sign for signed numeric values                            |
| `places N`                 | Digits after the decimal point (float)                             |
| `significant N`            | Significant digits (float)                                         |
| `group N`                  | Insert a single space every N digits or N binary bytes             |
| `limit N`                  | Maximum content length: N code points for text, N bytes for binary |
| `summary`                  | Binary only: print the `binary object N (M bytes)` placeholder     |

`width`, `places`, `significant`, `limit`, and `group` take a bounded `u32`
operand: a literal, an identifier, a direct call, or a parenthesised expression
(`width (p.x)`, `limit (w + 2)`). A typed literal needs parentheses (`width (5 as
u32)`). The operand must be unitless. The value is evaluated first, then the
modifier operands left to right; for a composite each operand is evaluated once
per clause and reused for every embedded value. A bare `u32` literal infers its
type, so `width 6` needs no conversion.

`places` and `significant` are mutually exclusive. `padding zeros` is rejected
with `left`, `center`, or a composite whose embedded values are only text.
`sign` applies to signed numbers; unsigned values print no sign. The sign counts
toward `width`; zero padding comes after the sign and outside `group`
separators; alignment spaces are outermost. `center` puts an odd remainder on
the left.

##### Numbers

Default float output is unchanged (shortest round-trip, plain decimal for
magnitudes in `[1e-4, 1e16)`, scientific outside). With `places` or `significant`,
rounding uses the **exact binary value** of the floating-point number and
round-half-to-even; it does not round an intermediate decimal string. Carries
propagate through the significant digits and may change the exponent.

```lale
var a as f64 = 2.5
var b as f64 = 3.5
var c as f64 = 9.99
var d as f64 = 1.2
var e as f64 = 1234.5
var f as f64 = 0.0000999999

write "{a format places 0}"                 // 2
write "{b format places 0}"                 // 4
write "{c format places 1}"                 // 10.0
write "{d format significant 4}"            // 1.200
write "{e format significant 3}"            // 1230
write "{f format significant 1}"            // 0.0001 (notation chosen after rounding)
```

`decimal` without `places`/`significant` uses shortest fixed digits;
`scientific` uses shortest scientific digits. Explicit `scientific` uses one
digit before the point and an explicit sign with at least two exponent digits
(`1.23e+05`). Zero with `places P` in scientific notation prints `0.` plus `P`
zeros and `e+00`; with `significant N` it prints `0.` plus `N - 1` zeros and
`e+00`; plain `scientific` prints `0e+00`. Negative zero keeps its sign
(`-0.0` with `places 1` is `-0.0`). `NaN`, `Infinity`, and `-Infinity` print as
those words and ignore `sign`, `group`, and `padding zeros`.

With `hexadecimal`, `octal`, or `binary`, an integer prints its absolute
magnitude with a leading `-` for negative signed values (sign-magnitude, never
two's complement), so the minimum of each signed type prints without overflow
(`-128` as `i8` in hexadecimal is `-80`). `significant` is float-only;
`group` applies to integer format kinds as digit groups.

All numeric formatting is locale-independent: the decimal separator is `.`, the
exponent marker is lowercase `e`, hex digits are uppercase, and `group` inserts a
single ASCII space.

##### Text, width, and limits

Text width and limits count Unicode code points, not bytes; a combining mark is a
code point of its own. `limit N` keeps the first N code points and appends `...`
when truncated (the dots do not count toward the limit); it applies before
`group` and `width`. `width` is a minimum and never truncates. A limit of 0
prints nothing for empty content and `...` for non-empty content.

Text literals gain the escapes `\{` and `\}` for literal braces. An unescaped
`}` remains valid. Nested slots (a text literal inside a slot expression) are a
compile-time error.

##### Binary and byte output

A `binary` value prints uppercase hexadecimal digits with no prefix and no
brackets (`0102AF`). Inside a composite (struct field, array element, enum
payload, lexicon value) the hex text is quoted (`"0102AF"`) so it cannot be read
as a number. `group N` groups N bytes left to right (`0102 0304 0506`), `limit N`
keeps N bytes and appends `...`, and `width` pads the rendered characters
(default alignment right). `padding zeros` and format kinds are rejected.

`format summary` prints the placeholder `binary object N (M bytes)` instead.
Only `summary` values participate in the per-operation label counter and
content-based dedup; numbering starts at 1 for each `write`, `write inline`, or
`debug` statement (shared by all its slots) or for each standalone
`as text format summary` conversion. The placeholder is unquoted inside a
composite and follows binary's default right alignment; explicit alignment and
`padding spaces` apply. `summary` is rejected on types with no binary value and
cannot be combined with `group` or `limit`.

A `byte` prints as two uppercase hex digits without `0x` (`50`). Inside a
composite it is quoted like binary (`{"flag": "50"}`). `byte` accepts no format
kinds and rejects `group`.

##### Composites, enums, arrays, and lexicons

A format clause on a composite is applied recursively to every embedded value.
A modifier that does not apply to a particular value is ignored for it; the
compiler rejects a clause whose modifier applies to no embedded value. This is
checked statically from the declared types (including a lexicon's declared value
type, even when the lexicon is empty). `width` and `limit` apply to an embedded
text value's content before composite quotation, so quotes are not counted.
Modifier operands are evaluated once per clause, not once per field.

Composite output remains human-readable and JSON-shaped in its type wrappers and
quoted fields, but it is not guaranteed valid JSON and is not a serialization
format. `as text` on a composite produces the same values-only representation as
`write`, including escaping of quotes, backslashes, and control characters in
text fields.

Enums render zero-argument variants as a bare name (`Point`) and payload variants
as `VariantName(fields)` with fields separated by `,`; a single field keeps its
parentheses (`Circle(3.14)`). Text, binary, and byte payloads are quoted, nested
composites keep their type wrapper, and modifiers recurse to applicable payload
fields. Arrays apply modifiers and quoting to their elements the same way.

##### Optionals, references, and pointers

Modifier applicability for an optional is static from the payload type: a
modifier accepted by the payload applies to a present payload and is ignored for
an absent value, except `width`, alignment, and `padding spaces`, which always
apply to the absent text `nothing`. `limit` is accepted only when its payload is
`text` or `binary`; an absent value is always limited as text in code points,
regardless of whether a present payload would limit bytes. Present values follow
payload alignment while absent `nothing` is left-aligned as text, so a mixed
optional column can jitter intentionally.

A reference reads through to its target's representation and uses the target's
modifier rules.

A raw `pointer` is rendered only by `debug` in a debug build (`--release` omits
`debug` statements). Pointer output is `0x` followed by uppercase hexadecimal
digits; null prints `0x0`; non-null addresses use natural width without leading
zeroes. Pointers accept `width`, alignment, and `padding spaces` but no format
kinds. `write p`, `p as text`, and a slot containing a pointer are compile errors
whose diagnostic suggests `debug p`. The same restriction applies to an optional
containing a pointer, a reference to a pointer, and a composite with a pointer
field; `debug` may render those values, including a pointer field inside a
composite as `{"value": "0x...", "type": "pointer"}`. Addresses are
runtime-dependent: pointer formatting exposes address information and can weaken
address-space layout randomisation, so use it for development diagnostics rather
than production logging.

##### Failures and migration

Computed `group 0` or `significant 0` is a runtime error; a constant `group 0`,
`significant 0`, or negative modifier operand is a compile error. Requests that
exceed output resources fail through the normal runtime error mechanism and are
never silently clamped or rounded to lower precision. Output statements format
all of their values into owned text before emitting anything: if formatting
fails, the statement produces no partial output and the error reaches the
normal error stack.

> **Output changes:** `binary` default output changed from the T-059 placeholder
> to uppercase hex; `byte` output lost its `0x` prefix. Use `format summary` for
> the placeholder and add a prefix in text if you need one. Other primitive
> defaults, including the default float representation, are unchanged.

---

### Unicode Identifier Examples

Lale supports Unicode in identifiers:

```lale
// Greek letters
var α as f64 = 3.14159
var β as f64 = 2.71828

// Subscript digits (within identifiers, not at start)
var x₀ as f64 = 0
var x₁ as f64 = 1
var v₂ as f64 = 9.8

var Δx as f64 = x₁ - x₀

// Hiragana
var こんにちは as text = "hello"
```

---

### I/O Statements

Lale separates program results from diagnostics. Results go to stdout with
`write`; diagnostics go to stderr with `log`, `warn`, and `alert`; `debug`
inspects a value in debug builds only.

```text
Lale has a built-in diagnostic model. It treats program results, diagnostics,
and developer introspection as different things. Program results go to stdout.
Diagnostics go to stderr. Developer inspection is debug-only. Errors can be
accumulated and surfaced explicitly. Logging verbosity is controlled by the
user, not hard-coded by the program.
```

```lale
write "Output to stdout"
log "Informational message"     // stderr, no color
warn "Output to stderr"         // stderr, yellow
alert "Fatal condition"         // stderr, red
var m as f64 = 10.0  <kg>
var v as f64 = 5.0  <m/s>
debug 0.5 * m * v^2      // value, type, unit, source location → stderr
                         // disabled in release mode (--release), like assert
```

`write` is the only output statement with an inline form. `write inline expr` writes without a trailing line feed — useful for building a line piece by piece. The diagnostic statements (`log`, `warn`, `alert`) and `debug` always emit a complete line (level token, UTC timestamp, absolute uptime, delta, message), so they have no inline form.

An output statement needs an operand whose type is already known. A literal takes
its type from its surroundings, and a bare array literal has no element type of
its own, so the output statements (`write`, `log`, `warn`) and `debug` reject it
with “needs a typed array operand”. Bind the literal to a declared variable
first:

```lale
var xs as array of i32 = [0]
write xs          // [0]
```

Each `log`, `warn`, and `alert` entry is a tab-separated line on stderr:

```text
<Level>\t<UTC timestamp>\t<uptime s>\t<delta µs>\t<message>
```

- `<UTC timestamp>` is the wall-clock time (`__lale_timestamp()`), an ISO-8601
  UTC string such as `2026-10-24T12:00:00Z` — or empty when wall-clock time is
  unavailable (for example, a bare-metal target without a supplied hook).
- `<uptime s>` is `__lale_read_uptime()` expressed as a float in **seconds**
  (nanoseconds ÷ 10⁹). It shows the order of magnitude at a glance.
- `<delta µs>` is the time since the previous emitted log, in **whole
  microseconds** (a signed integer). The first log of a program has delta `0`.

For example, `log "starting"` prints `Log` + a UTC timestamp + the uptime in
seconds + the delta in microseconds + `starting`, separated by tabs. Debug
builds insert the source file, line, and function after the delta column and
before the message.

Two details of the columns are deliberate design decisions:

- **Flexible vs. fixed decimals.** The `<uptime s>` column currently uses the
  shortest round-trip float formatter (so it may print `1356618` or
  `1356617.906694`). It will switch to a fixed six decimal places once
  fixed-length number formatting exists (see `doc/TODO.md`).
- **A negative delta is a signal, not an error.** The delta column is signed.
  Under single-threaded execution it is always ≥ 0, but a future multithreaded
  run can race on the shared "last log" cell and briefly produce a negative
  value — which surfaces the race rather than crashing.

#### Log level

The verbosity of `log`, `warn`, and `alert` is controlled at runtime by the
`LALE_LOG_LEVEL` environment variable — the **user** of a program decides, not
its author:

| Value   | Emits                            |
| ------- | -------------------------------- |
| `log`   | `log`, `warn`, `alert` (default) |
| `warn`  | `warn`, `alert`                  |
| `alert` | `alert` only                     |
| `off`   | nothing                          |

```bash
LALE_LOG_LEVEL=warn ./my_program
```

Any other value aborts the program with an error at startup. A suppressed
statement does not evaluate its argument — at level `alert`,
`warn "the temperature {t} is high"` neither reads `t` nor builds the string.
`debug` is not affected by `LALE_LOG_LEVEL`; it is gated at compile time.

#### Multi-line strings

Multi-line text is expressed with **triple-quoted strings**, which support
embedded expressions:

```lale
fn print_report(date as text, count as i32, error_count as i32) returns nothing
    var report as text = """
Report for {date}
   Items processed: {count}
   Errors encountered: {error_count}
"""
    write report
end fn
```

A triple-quoted string is an ordinary string expression — it can be passed to
functions, returned, concatenated with `~`, or written directly. To build text
incrementally (for example, inside a loop), concatenate with `~`.

#### Reading Input

The `read` statement auto-defines its target as `text` — no `var` is needed:

```lale
read userInput as text
// Type conversion with error handling via optional types:
var val as f64? = nothing
val = parse_float(ref to userInput)
if val has value
    write value of val
else
    write "invalid input"
end if
```

---

### Compile-Time Statements

Execute conditions at compile time. Compile-time conditions support boolean logic, arithmetic operations, and comparisons on signed integers (i64):

```lale
#if #debug
    write "Debug mode enabled"
#end if

#fail "This build configuration is not supported"
#warn "Deprecated feature used"
```

Compile-time blocks follow the same rule as runtime blocks: every body must
contain at least one statement. An empty `#if`, `#else`, `#when`, or `#match`
arm is a parser error — use `move on` or `missing code` for an explicit no-op.

#### Compile-Time Arithmetic

`#if` conditions can evaluate arithmetic expressions at compile time, similar to C's preprocessor `#if` directives. This enables feature flags and configuration based on computed values:

##### Supported Operations on Signed Integers

- Arithmetic: `+`, `-`, `*`, `/`, `%`
- Comparison: `<`, `<=`, `>`, `>=`, `==`, `!=`
- Logical: `and`, `or`, `xor`, `not`
- Grouping: parentheses `(` `)`

##### Boolean Requirement

Compile-time conditions must be boolean expressions. Integer literals and arithmetic operations require explicit comparison (no implicit int-to-bool conversion). This follows Lale's principle of no implicit type conversions.

##### Valid

```lale
#if 5 > 3          // Comparison returns boolean
#if 2 + 3 > 4      // Arithmetic compared, returns boolean
```

##### Invalid (Will Cause Compile Error)

```lale
#if 5              // Integer literal without comparison
#if 2 + 3          // Arithmetic without comparison
#if -5             // Negation without comparison
```

##### Example: Feature Toggles Based on Comparison

```lale
#if 10 > 5 and #posix
    var HAS_ADVANCED_FEATURES as bool = true
    write "Advanced features enabled"
#else
    var HAS_ADVANCED_FEATURES as bool = false
    write "Using basic mode"
#end if
```

##### Example: Conditional Compilation with Arithmetic

```lale
#if 2 + 3 > 4
    var optimization_level as i32 = 3
#else if 2 * 2 == 4
    var optimization_level as i32 = 2
#else
    var optimization_level as i32 = 1
#end if

write "Optimization level: {optimization_level}"
```

> **Note:** Compile-time `#else if` is still supported; only the runtime `else if` was removed.

##### Operator Precedence

Follows standard mathematical rules:

1. Parentheses `(` `)`
2. Unary operators: `-` (negation), `not`
3. Multiplication/Division/Modulo: `*`, `/`, `%`
4. Addition/Subtraction: `+`, `-`
5. Comparisons: `<`, `<=`, `>`, `>=`, `==`, `!=`
6. Logical AND: `and`
7. Logical OR: `or`

##### Example: Operator Precedence

```lale
// Evaluates as: 2 + (3 * 4) = 14 > 10
#if 2 + 3 * 4 > 10
    var result as text = "true"
#else
    var result as text = "false"
#end if

// Use parentheses for explicit grouping
#if (2 + 3) * 4 > 15
    var combined as text = "true"
#else
    var combined as text = "false"
#end if
```

##### Error Handling

Division by zero and modulo by zero in compile-time expressions are not evaluable and will cause the condition to be treated as unevaluated (neither true nor false branch is guaranteed).

---

### Compiler Constants

Compiler constants provide source location, context, and platform information at compile time:

| Constant            | Type | Value                                              |
| ------------------- | ---- | -------------------------------------------------- |
| `#source_file`      | text | Current source file path                           |
| `#source_line`      | i32  | Current line number                                |
| `#function_name`    | text | Current function name (or `"<global>"`)            |
| `#compiler_version` | text | Compiler version from Cargo.toml                   |
| `#compile_time`     | text | Compilation timestamp                              |
| `#main`             | bool | Is this the main module?                           |
| `#posix`            | bool | Does the target provide a POSIX-shaped C library?  |
| `#linux`            | bool | Is the target Linux or Android?                    |
| `#darwin`           | bool | Is the target Darwin (macOS, iOS, tvOS, watchOS)?  |
| `#wasi`             | bool | Is the target the WebAssembly System Interface?    |
| `#windows`          | bool | Is the target Windows?                             |
| `#debug`            | bool | Is the build in debug mode? (false with --release) |

#### Basic Usage

```lale
write #source_file
write #source_line
write #function_name
write #compiler_version
```

#### Version Information in Output

```lale
write "Built with Lale {#compiler_version}"
write "Code from {#source_file} at line {#source_line}"
write "Function: {#function_name}"
```

#### Platform-Specific Conditional Compilation

```lale
#if #posix
    var path_separator as text = "/"
    write "Running on POSIX system"
#else
    var path_separator as text = "\\"
    write "Running on Windows"
#end if

write "Path separator: {path_separator}"
```

#### Combining Multiple Constants

```lale
#if #posix and #source_file == "production.lale"
    write "Production build on Unix/Linux/macOS"
#else if #windows and #source_file == "production.lale"
    write "Production build on Windows"
#else
    write "Development build"
#end if
```

The `#posix` and `#windows` constants enable platform-specific code paths without requiring separate compilation. Only the selected branch is included in the final compiled program. Compile-time `#else if` is still supported; only the runtime `else if` was removed.

---

### Introspection Operators

| Operator        | Description                           |
| --------------- | ------------------------------------- |
| `#type of expr` | Returns type as string                |
| `size of expr`  | Returns shallow content size in bytes |
| `#unit of expr` | Returns unit as string                |

Arrays also expose five read-only members: `.elements` is the total element
count (a product over the dimensions for a rectangular array), `.dimensions` is
a rank-1 `array of u64` holding the per-dimension counts, `.rank` is a unitless
`u64` — the number of dimensions, not a count of elements — `.ptr` is the raw
`pointer` to the element storage (`null` when nothing is allocated), and
`.capacity` is the allocated slot count of a rank-1 array. `.elements`,
`.dimensions`, and `.capacity` carry the `<elements>` unit; `size of` carries
`<bytes>`. A rectangular array has no `.capacity`. For rank 1, `capacity >=
elements` always, `grow` never decreases `capacity`, and `shrink` never
increases it (the growth policy is unspecified). Assigning to any of these
members is a compile error.

`size of` measures **content**: an array's elements (`count × element size`),
the bytes of a `text` or `binary`, and otherwise the value's storage size — a
struct is the sum of its field layout, an enum is its discriminant-and-payload
block, and an optional is its presence flag plus the payload. An array, `text`,
or `binary` size is a property of the value, so it is read when the query runs;
every other type's size is a compile-time fact.

The operand must have a type. A bare array literal (`size of [1, 2, 3]`) or a
bare numeric literal (`size of 1`) has no type of its own, so it is a compile
error — bind it to a declared variable (or write `1 as i32`) first.

```lale
var x as i32 = 42
write #type of x      // "i32"
write size of x       // 4
write #unit of speed  // m/s

var xs as array of i32 = [10, 20, 30]
write xs.elements     // 3
write xs.dimensions   // [3]
write size of xs      // 12

type Point
    x as f64
    y as f64
end type

var p as Point = Point(1.0, 2.0)
write size of p       // 16
```

---

### The Constant π

`π` is the one mathematical constant that is part of the language itself, rather
than the standard library. There is no ASCII alias — `pi` is an ordinary name you
are free to use. The value of `π` is `3.141592653589793`, and it has no unit.

`π` behaves like a floating-point literal: it takes the width the surrounding
expression needs, so no cast is required. In an `f64` calculation it is an `f64`;
in an `f32` or `f16` calculation it takes that width automatically. When there is
no context to infer from — for example `write π` — it defaults to `f64`.

```lale
var r as f64 in <m> = 2.0
var circumference as f64 in <m> = 2.0 ⋅ π ⋅ r
var area as f64 in <m^2> = 0 <m^2>
area = π ⋅ r²
var quarter as f32 = π / 2.0   // π infers f32 — no cast required
```

You cannot define your own `π`: it is reserved. A `var π`, a parameter named `π`,
or a function named `π` is a compile-time error, in any scope. This is the one
exception to Lale's "no reserved keywords" rule.

`π` is the _only_ built-in constant. Every other candidate symbol is already
overloaded in physics and engineering — `e` (Euler's number or elementary
charge), `γ` (Euler–Mascheroni or Lorentz factor), `φ` (golden ratio or electric
potential), and so on — so they live in the standard library under explicit names
instead. See `ARCHITECTURE.md` §5.26 for the rationale and implementation.

---

### Type Conversion

#### Lale Requires Explicit Type Conversions

The language does not perform implicit type coercion, ensuring that the programmer's intent is always clear and preventing subtle bugs from hidden conversions.

Use the `as` keyword for **widening** value conversions between numeric types:

```lale
var x as i32 = 42
var y as f64 = x as f64    // Explicit widening: i32 → f64 (OK)
var z as i64 = x as i64    // Explicit widening: i32 → i64 (OK)
```

#### Conversion Rules

| Conversion Type            | Allowed | Example                                           |
| -------------------------- | ------- | ------------------------------------------------- |
| Widening integer           | ✅      | `i32 as i64`, `u8 as u32`                         |
| Widening float             | ✅      | `f32 as f64`                                      |
| Integer to float           | ✅      | `i32 as f64`, `u32 as f64`                        |
| Same-width signed↔unsigned | ❌      | `i32 as u32`, `u32 as i32` (use `unsafe bitcast`) |
| Narrowing integer          | ❌      | `i64 as i32` (rejected)                           |
| Narrowing float            | ❌      | `f64 as f32` (rejected)                           |
| Float to integer           | ❌      | `f64 as i32` (rejected)                           |
| String ↔ Numeric           | ❌      | `text as i32` (rejected)                          |
| Bool ↔ Numeric             | ❌      | `bool as i32` (rejected)                          |
| Numeric → Char             | ✅      | `48 as char` → '0'                                |

#### Signed↔Unsigned Conversions Require `unsafe bitcast`

A plain `as` conversion between signed and unsigned integers of the same width is
**rejected** because it can silently change the value: a negative signed value
becomes a large unsigned value, and an unsigned value above the signed maximum
does not fit. The compiler cannot prove a variable's value is non-negative at
compile time, so it rejects the conversion.

```lale
var i as i64 = -5
var j = i as u64    // ❌ ERROR: lossy conversion not allowed
```

Literal values are still accepted when they fit the target range (a compile-time
check):

```lale
var a as u64 = 5 as u64     // ✅ 5 fits in u64
var b as u64 = -5 as u64    // ❌ -5 is out of range for u64
```

For explicit bit reinterpretation, use the prefix `unsafe bitcast` operator. The
source and target must have the same bit width:

```lale
var i as i64 = -5
if i >= 0
    var j as u64 = unsafe bitcast i as u64    // ✅ explicit, guarded
else
    error "A negative value {i} cannot be converted to an unsigned integer"
end if
```

`unsafe bitcast` reinterprets the two's-complement bit pattern; it does **not**
perform a value conversion. To widen first and then reinterpret, chain the
operations explicitly: `unsafe bitcast (x as i64) as u64`.

#### Semantic Conversions: Numeric to Character

Lale supports **semantic conversions** from numeric values to character type. Unlike narrowing conversions (which are forbidden), semantic conversions are **category changes without data loss**:

```lale
// Convert numeric values to their corresponding Unicode characters
var ascii_0 as char = 48 as char      // '0'
var ascii_A as char = 65 as char      // 'A'
var emoji as char = 0x1F600 as char   // 😀

// Practical use: integer-to-string conversion
var num as u64 = 123
var str_num as text = ""
str_num = __lale_u64_to_str(num)  // "123"
```

##### Why This Is Allowed

Semantic conversion changes the _category_ of the value (number → character), while narrowing loses information _within the same category_ (u64 → u8). The principle: category changes are safe, information loss is not.

##### Valid Range

Unicode codepoints must be in the valid range (0x00000000 to 0x10FFFF).

##### Design Principle

This distinction enables integer-to-string conversion in the standard library. For example, `__lale_u64_to_str()` converts digit values (0-9) to ASCII characters ('0'-'9') using semantic conversion:

```lale
var n as u64 = 123
var digit as u64 = n % 10               // 0-9, type u64
var char_code as u64 = 48 as u64 + digit  // ASCII code for '0'-'9'
var char_val as char = char_code as char  // ✓ Semantic conversion
write char_val to buffer
```

No narrowing of numeric information occurs—the numeric value is simply reinterpreted as a Unicode codepoint.

##### Units Are Preserved

Through type conversions:

```lale
var distance as i32 in <m> = 100
var d as f64 = distance as f64    // d has type f64 and unit <m>
```

#### Numeric Literal Conversions

Lale allows numeric literals to convert to any numeric type, as long as the literal value fits within the target type's range (compile-time validation):

```lale
// ✅ ALLOWED - Literals that fit in the target type
var a as u8 = 1 as u8           // 1 fits in u8 (0..255)
var b as u8 = 255 as u8         // 255 is max u8
var c as i8 = -128 as i8        // -128 is min i8

// ❌ NOT ALLOWED - Literals out of range
var d as u8 = 256 as u8         // Error: 256 > 255
var e as i8 = 128 as i8         // Error: 128 > 127
var f as i8 = -129 as i8        // Error: -129 < -128
```

Numeric literals are known at compile time, so the compiler can verify they fit in the target type. This allows natural patterns like `1 as u8` without requiring the user to pick the "right" literal type.

##### Variable Narrowing Is Still Rejected

The compiler cannot verify unknown values fit at compile time:

```lale
var x as i32 = 100
var y as i8 = x as i8           // Error: narrowing conversion rejected
```

#### Unsigned Arithmetic Overflow Detection

When performing subtraction with unsigned integer types (`u8`, `u16`, `u32`, `u64`), the compiler detects potential underflow at compile time:

```lale
var a as u32 = 5
var b as u32 = 10
var c as u32 = 0
c = a - b    // ❌ ERROR: underflow risk (5 - 10 cannot fit in u32)
             // Solution: use a wider signed type
             // var c as i64 = (a as i64) - (b as i64)

// Literal subtraction: compiler can compare values at compile time
var safe as u32 = 100 - 50    // ✅ OK: 100 > 50, no underflow

// Constant-variable subtraction: also compared at compile time
var x as u32 = 100
var y as u32 = 50
var ok as u32 = x - y    // ✅ OK: x (100) ≥ y (50)
```

##### Detection Rules

- If both operands are compile-time constants (literals **or** variables whose value is provably constant and cannot change): compare their values. `100 - 50` is safe; `5 - 10` is not.
- If either operand's value is unknown (a function parameter, a runtime value, or a variable that was reassigned, address-taken, referenced (`ref to`), `export`ed, or `import`ed): reject conservatively and suggest signed integers.
- Overflow in addition and multiplication (`u8..u64 + u8..u64`, `u8..u64 * u8..u64`) on **constant** operands is now detected at compile time (see "Constant Integer Overflow Detection" below); non-constant operands trap at runtime (`CheckedAdd`/`CheckedMul`).

#### Constant Integer Overflow Detection

Constant integer arithmetic is checked at compile time. When both operands of
`+`, `-`, `*`, or `⋅` fold to known constants and the result would overflow or
underflow the declared type, the compiler rejects the program:

```lale
var a as i8 = 127
var b as i8 = 0
b = a + 1    // ❌ ERROR: `a` is a known constant 127, so `a + 1` overflows i8
```

Non-constant operands (e.g. function parameters) trap at runtime instead.
`--unchecked-overflow` disables both the compile-time check and the runtime trap.

#### Floating-Point `NaN` and Infinity Traps

A floating-point operation whose result is `NaN` or `±Inf` aborts at runtime.
`NaN` is IEEE 754's silent-error vector — it propagates through arithmetic and
makes every comparison false — and `±Inf` (overflow to infinity) is a silent loss
of precision that propagates into later arithmetic. Lale treats both as errors
rather than letting them silently corrupt a result, the float counterpart of
integer-overflow trapping.

```lale
var a as f64 = 0
a = 1e308 * 1e308    // ❌ infinity — aborts with an error
var b as f64 = 0
b = (-1.0) ^ 0.5     // ❌ NaN — aborts with an error
```

#### Division by Zero Detection

For `/`, `%`, `/=` and `%=`, the compiler warns when it cannot prove the divisor is non-zero.
The warning is suppressed when either of the following holds:

- a surrounding `if` / `when` / `match` guard proves the exact divisor expression is non-zero
  (for example, `when y != 0` before `x / y`); or
- the compiler can prove the divisor expression is a **constant** that is non-zero.

The constant proof covers non-zero literals (`7`, `4.0`, `0x4`) and products, quotients, and
negations built from them and from variables the compiler can prove are constant. A variable
counts as a constant only if it was initialized to a non-zero literal **and** can never change:
it is never reassigned, never has its address taken with `pointer to`, never referenced (`ref to`), and
is not `export`ed or `import`ed. So a divisor like `4 ⋅ π` — where `π = 3.141592653589793` is a
never-mutated constant — is provably non-zero and does not warn.

Constant sums and differences fold exactly (`5 + 5` is non-zero, `5 + -5` is zero), so
`a + b` and `a - b` are proven non-zero whenever their operands have a known declared type and
fold to a non-zero value. Bare-literal combinations with no declared type remain conservative.
The check is intentionally conservative: when in doubt, it warns.

#### Conversion Chains

Conversions chain naturally as a left-to-right pipeline. Each `as` step is validated independently:

```lale
var x as i32 = 42
var result as f64 = x as i64 as f64         // i32 → i64 → f64
```

For readability, intermediate variables can document the conversion strategy:

```lale
fn widening_chain() returns nothing
    var x as i32 = 42
    var as_u32 as u32 = unsafe bitcast x as u32     // Step 1: bit reinterpretation
    var result as f64 = as_u32 as f64            // Step 2: unsigned → float
    write result
end fn
```

Helper functions encapsulate frequent patterns:

```lale
fn i32_to_f64(value as i32) returns f64
    var as_u32 as u32 = unsafe bitcast value as u32
    return as_u32 as f64
end fn
```

#### Pointer Conversions

Lale allows explicit conversion from **unsigned integer types only** (`u8`, `u16`, `u32`, `u64`) to `pointer`:

```lale
// ✅ ALLOWED - Unsigned integers to pointer
var null_ptr as pointer = 0 as pointer
var addr as u64 = 0x7FFF0000
var ptr as pointer = addr as pointer
var small as u8 = 0
var ptr2 as pointer = small as pointer

// ❌ NOT ALLOWED - Signed integers cannot convert to pointers
var x as i32 = 42
var p as pointer = x as pointer  // Error: "Only unsigned integers"
```

##### Rationale

This enables low-level programming patterns like null pointer initialization and FFI interoperability while maintaining type safety by restricting conversions to unsigned integers only.

##### Conditions Must Be Boolean

Unlike C-like languages where any non-zero value is "truthy," Lale requires boolean expressions in conditions:

```lale
var x as i32 = 42
var active as bool = true

if active              // OK: boolean variable
    write "active"
end if

if x > 0               // OK: comparison produces boolean
    write "positive"
end if

// if x                // ERROR: i32 is not boolean
//     write "truthy"  // Lale rejects implicit truth testing
// end if
```

This explicit approach reduces errors by ensuring the source code accurately reflects the program's behavior.

For low-level bit reinterpretation (unsafe), use `unsafe bitcast`. There are two forms:

**Pointer dereference** (postfix): `unsafe value at p unsafe bitcast` reinterprets the
bits at a pointer as the target type:

```lale
var bar as f32 = 42.0
var p as pointer = pointer to bar
var bits as u32 = 0
bits = unsafe value at p unsafe bitcast    // reinterprets f32 bits as u32
```

**Numeric bitcast** (prefix): `unsafe bitcast expr as T` reinterprets the bits of a
numeric value as `T` (source and target must have the same bit width):

```lale
var i as i64 = -5
var j as u64 = 0
j = unsafe bitcast i as u64    // reinterprets the i64 bits as u64
```

The `unsafe bitcast` operator makes the dangerous bit-reinterpretation operation
explicit in the code. Bit reinterpretation never performs a value conversion — it
just re-reads the same bit pattern under a different type.

##### Restriction

The source variable must be unitless. Bit reinterpretation is meaningless for dimensional values:

```lale
// ❌ ERROR: source has physical unit
var distance as f32 in <m> = 5.0
var p as pointer = pointer to distance
var bits as u32 = 0
bits = unsafe value at p unsafe bitcast    // Error: cannot unsafe bitcast value with unit <m>

// ✅ OK: use a unitless value
var raw as f32 = 42.0                       // no unit declared or inferred
var p2 as pointer = pointer to raw
var bits2 as u32 = 0
bits2 = unsafe value at p2 unsafe bitcast    // OK: source is unitless
```

Note: Lale infers units from the right-hand side. If you assign a value with a unit to a variable without a declared unit, the unit is inferred (not stripped). There is currently no syntax to strip units from a value.

---

### Unused Symbol Detection

Lale automatically detects and warns about unused variables, functions, parameters, and loop variables. This helps you identify and remove dead code:

```lale
var unused_var as i32 = 5           // warning: Unused variable 'unused_var'
var used_var as i32 = 10
write "Value: {used_var}"

fn unused_fn() returns nothing       // warning: Unused function 'unused_fn'
    write "Hello"
end fn

fn used_fn() returns nothing
    write "World"
end fn

fn has_unused_param(x as i32, y as i32) returns i32  // warning: Unused variable 'y'
    return x + 10
end fn

used_fn()
```

Warnings are **not** emitted for:

- **Exported symbols** (`export var`, `export fn`) — may be used by other modules
- **Imported symbols** (`import var`, `import fn signature`) — provided externally
- **Variables named `_`** — the underscore name explicitly signals an intentionally discarded value, commonly used when calling functions that return a value you don't need:

  ```lale
  fn close_quietly(fd as i32) returns nothing
    var _ as i32 = closeFile(fd)  // no warning: intentionally discarded
  end fn
  ```

---

### Comments

Lale supports single-line comments (`//`) and documentation comments (`///`).
Comment/doc attachment follows the same rules for **every** statement:

```lale
// Standalone comment (separated from the next statement by a blank line)

// Leading comment (directly above, no blank line)
var x as i32 = 5   // trailing inline comment

/// Documentation comment attached to the next item
fn documented() returns nothing
    write "I am documented"
end fn
```

- A comment or `///` doc **directly above** a statement (no blank line) becomes
  that statement's leading comment. Multiple comment lines attach in source
  order.
- An **inline** comment on the **same line** after a statement becomes its
  trailing comment.
- A comment **separated by a blank line** is a standalone comment node,
  preserved in source order.
- A comment on a **new line after** a statement is standalone even without a
  blank line — only a same-line comment is trailing. The next statement's leading
  comment is the one directly above it.
- **Indentation is tolerated** on comment lines and on the statement, so the same
  rules apply inside functions, loops, and test cases as at module scope.
- `///` documentation comments follow exactly the same placement rules as `//`.

Test suites and test cases follow these same rules: a comment directly above a
`test case` attaches to that case, while a standalone comment between cases (or
before `end test suite`) is preserved as its own node.

---

## Example Program

```lale
/// Calculate kinetic energy
fn kineticEnergy(mass as f64, velocity as f64) returns f64
    return 0.5 * mass * velocity ^ 2
end fn

var m as f64 = 10
var v as f64 = 5

var energy as f64 = 0
energy = kineticEnergy(m, v)
write "Kinetic energy: {energy} Joules"

loop var i as u32 from 1 to 5
    var scaled as f64 = 0
    scaled = kineticEnergy(m, v * (i as f64))
    write "At velocity {v * (i as f64)}: {scaled} J"
end loop
```

### Unit Mismatch Example

The following example demonstrates a unit mismatch error. The function `kineticEnergy` does not specify units for its parameters and return value, so they are inferred from the units of the arguments at each call site.

Since `m` is in `<g>` and `v` is in `<m/s>`, the function returns `<g*m^2/s^2>`. However, the result is assigned to a variable `energy` with declared units of `<kg*m^2/s^2>`, which does not match. The compiler will raise an error:

```lale
fn kineticEnergy(mass as f64, velocity as f64) returns f64
    return 0.5 * mass * velocity ^ 2
end fn

var m as f64 = 10 <g>
var v as f64 = 5 <m/s>
var energy as f64 in <kg*m^2/s^2> = 0 <kg*m^2/s^2>
energy = kineticEnergy(m, v)  // ERROR: unit mismatch
// Function returns <g*m^2/s^2>, not <kg*m^2/s^2>
```

---

## Types

Lale supports **user-defined types** — composite types (similar to C structs) that group multiple fields into a single entity. Types are defined with `type ... end type` and instantiated via auto-generated constructor functions:

```lale
type Person
    name as text
    age as i32
end type

var p as Person = Person("Alice", 30)
write "{p.name} is {p.age} years old"
```

A `type` must declare at least one field — an empty `type` is a parser error.

### Fields Holding Arrays

A field may hold a dynamic array. The type owns it, so construction, copying,
whole-field assignment, and destruction all follow the array's value rules:

```lale
type Bag
    items as array of i32
    label as text
end type

var b as Bag = Bag([1, 2, 3], "first")
write b.items.elements        // 3
b.items[1] = 10               // write one element
b.items = [4, 5]              // whole-field assignment; the old buffer is released

var c as Bag = b              // deep copy: `c.items` has its own buffer
c.items[1] = 99
write b.items[1]              // 10 — `b` is untouched
```

`ref to b.items` gives a reference to the field's array. A field is resized the
same way as a variable: `grow b.items by [6, 7]`.

A field may also be written `inline array of T of n elements`. It stores exactly
`n` elements inside the type with no descriptor at all, so `n` must be a
constant; reading the field yields a `ref of array of T` view over those bytes.
Use it for fixed-size storage only — an ordinary array field is dynamic.

```lale
type Grid
    values as inline array of i32 of 3 elements
end type

var g as Grid = Grid([7, 8, 9])
write g.values[1]             // 7 — the field reads as a reference
```

### Fields Holding Lexicons

A field may hold a lexicon. The type owns it, so construction, copying,
whole-field assignment, and destruction follow the lexicon's value rules:

```lale
type Registry
    settings as lexicon of text to f64
    label as text
end type

var s as lexicon of text to f64 = {"gain": 2.0, "offset": 0.5}
var r as Registry = Registry(s, "amp")
"gain" in r.settings = 3.0

var r2 as Registry = r        // deep copy: `r2.settings` has its own entries
"gain" in r2.settings = 9.0
var original as f64? = "gain" in r.settings
when original has value
    write value of original    // 3.0 — `r` is untouched
end when
```

A lexicon field is mutated in place through the field receiver
(`"gain" in r.settings = 3.0`). A whole-field assignment releases the old lexicon
and stores the new one (`r.settings = other`). An enum variant may also carry a
lexicon payload, and an array may have lexicon elements
(`array of lexicon of text to i64`). A lexicon field can be referenced with `ref to r.settings` (a storage
reference), and passing a lexicon by value or as a `ref of lexicon` reference
works through the ordinary parameter rules (see [Lexicons](#lexicons)).

### Fields with Physical Units

Fields can carry physical unit annotations, consistent with Lale’s first-class unit support. The compiler enforces unit matching on constructor arguments:

```lale
type Measurement
    value as f64 in <m>
    tolerance as f64 in <mm>
end type

var m as Measurement = Measurement(5.0 <m>, 0.1 <mm>)   // ✅ units match
// var bad as Measurement = Measurement(5.0 <s>, 1.0)   // ❌ ERROR: unit mismatch
```

Field reads infer the field’s declared unit — `m.value` has type `f64` in `<m>`. A variable without a declared unit picks it up automatically:

```lale
fn read_measurement() returns nothing
    var v as f64 = m.value       // v infers unit <m> from m.value
    write v
end fn

fn bad_unit() returns nothing
    var w as f64 in <s> = m.value // ❌ ERROR: inferred <m> doesn’t match declared <s>
end fn
```

### Field Visibility

Fields can be marked `private` to restrict access to within the defining module. From outside the module, reading or writing a private field produces a compile error:

```lale
type Config
    private api_key as text
    timeout as i32
end type

var cfg as Config = Config("sk-12345", 30)
var timeout as i32 = 0
timeout = cfg.timeout       // ✅ public field: always accessible
// var key as text = cfg.api_key         // ❌ ERROR: private field (outside defining module)
```

Within the same module, private fields are freely accessible — the same access rules as all other symbols.

### Error Message

When a private field is accessed from outside its defining module, the compiler emits:

```text
Cannot access private field 'key' of type 'Secure' from outside its defining module 'types'
```

### Planned for Future Phases

- Methods and functions within types

### Composite Type Formatting

Struct types use JSON-shaped output for both `debug` and `write`/embedded values. In `debug`, each field is `{"value": ..., "type": ..., "unit": ...}`; the `"unit"` key is omitted when the field has no unit, and units are bare (`"s"`, not `"<s>"`). In `write`/embedded values, fields print their bare value with no type or unit metadata:

```lale
type Point
    x as f64
    y as f64
end type
var p = Point(1.5, 2.5)
debug p    // {"Point": {"x": {"value": 1.5, "type": "f64"}, "y": {"value": 2.5, "type": "f64"}}}
write "{p}"   // {"Point": {"x": 1.5, "y": 2.5}}
```

Binary values print as uppercase hexadecimal digits by default, never as their internal `ptr`/`bytes` descriptor and never as raw bytes. Inside a composite they are quoted (`"0102AF"`) so they cannot be read as a number. `format summary` selects the T-059 placeholder `binary object N (M bytes)` instead; numbering is per output operation in first-encounter order, equal contents share a label, and the counter resets across prints.

### Formatting Rules

| Feature         | `debug`                                                                                  | `write` / embedded values                                                                          |
| --------------- | ---------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| Simple types    | `value as type in unit` (bare unit; no suffix if unitless)                               | `value` (values only, no unit)                                                                     |
| Composite types | JSON with `{"value": ..., "type": ..., "unit": ...}` per field, no suffix                | JSON, values only, no type or unit                                                                 |
| Arrays          | JSON with `"type"`, optional bare `"unit"`, `"dimensions"`, and `"values"`               | `[a, b, ...]`                                                                                      |
| Lexicons        | `{"key": value}`; scalar values carry metadata; non-text keys use `=>`                   | `{"key": value}`; values only, text quoted                                                         |
| Binary values   | `{"value": "0102AF", "type": "binary"}` in fields; `format summary` uses the placeholder | `0102AF` at top level, quoted inside composites; `format summary` uses `binary object N (M bytes)` |
| Enum variants   | `VariantName(fields)`; zero-argument variants are a bare name                            | `VariantName(fields)`; zero-argument variants are a bare name                                      |

In `debug`, struct fields use `{"value": ..., "type": ..., "unit": ...}`; the `"unit"` key only appears when the field has a physical unit, and unit text is always bare (`"s"`, `"m/s"`, `"K³"`). `#unit of` also returns the bare unit text. Angle brackets remain source syntax only (`f64 in <s>`, `0.05 <s>`).

### Enums

Lale supports **enums** — Rust-style algebraic data types where each variant can carry typed data. Enums are defined with `enum ... end enum` and variants are accessed via the `.` separator:

```lale
// Multi-line definition
enum Shape
    Circle(f64)
    Rectangle(f64, f64)
    Point
end enum

// Single-line definition (variants separated by whitespace)
enum Color red green blue end enum

var s1 as Shape = Circle(3.14)              // bare name: no path needed
var s2 as Shape = Shape.Rectangle(3.0, 4.0)  // path name: enum-qualified via .
var s3 as Shape = Point
var c  as Color = Color.red
```

A trailing comma is allowed in a variant's field list:

```lale
enum Shape
    Circle(f64,)
    Rectangle(f64, f64,)
end enum
```

An `enum` must declare at least one variant — an empty `enum` is a parser error.

#### Variant Constructors

Each variant has an auto-generated constructor function that takes the variant's fields as arguments and returns a value of the enum type. Variants can be called with or without the enum qualifier.

#### Debug Output

The `debug` statement formats enum values as `VariantName(val1, val2, ...)`:

```lale
debug s1  // DEBUG: s1 = Circle(3.14) as Shape
debug s3  // DEBUG: s3 = Point as Shape
```

#### Embedded Values

Enum values format automatically in strings using the same `VariantName(val1, ...)` representation:

```lale
write "Current shape: {s1}"  // outputs: Current shape: Circle(3.14)
write "Color picked: {c}"    // outputs: Color picked: red
```

A variant field may be an `array of T`; it is formatted like any other array
value:

```lale
enum Payload
    Empty
    Numbers(array of i32)
end enum

var p as Payload = Numbers([1, 2, 3])
write "{p}"  // outputs: Numbers([1, 2, 3])
```

#### Type Safety

Enum values cannot be compared with non-enum types — the compiler rejects `enum_value > 5` at compile time. Comparisons between enum values of the same type are supported.

#### Pattern Matching

Use the `switch` statement to destructure enum values with exhaustive variant checking and pattern binding. See [§ Switch / Case — Comparing a Value](#switch--case--comparing-a-value).

For an advanced example that combines enums, functions, and `switch` (the visitor pattern and the expression problem), see [Advanced Lale Programming](advanced.md).

## Documentation

- [Standard Library Reference](stdlib.md) — Built-in functions and system modules
- [Compiler Architecture](ARCHITECTURE.md) — For compiler developers
- [TODO List](TODO.md) — Planned features
- [Advanced Lale Programming](advanced.md) — Advanced techniques and idioms
