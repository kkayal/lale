---
number: LDP-0009
title: "Platform Properties: Per-Target Types, Portable Accessors, JSON Reflection"
status: draft
scope: stdlib
milestone: TBD # see O6
author: Kağan Kayal
revision: 2
created: 2026-12-11
decided: null
implemented: null
supersedes: null
superseded-by: null
docs-touched:
  - lale.md
  - stdlib.md
  - ARCHITECTURE.md
impl-ref: null # not yet implemented
---

# Platform Properties: Per-Target Types, Portable Accessors, JSON Reflection

> **Terminology:** Terms in this record follow the [Lale Terminology](../terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the lower-level terms used here — variable, binding, storage slot, descriptor, reference, copy, and move — read it. The terminology guide is non-normative for language rules; this record defines the rules.

## 1. Objective

Give Lale programs a first-class way to read **properties of the platform they are running on** — boot-time counter, CPU count, OS name, CPU model, clock frequencies, die temperature, battery state, and similar — with units and precision preserved and with the honesty the language expects: a property that is absent on a target is absent at compile time, not a silent `nothing` at runtime.

This is deliberately **not** device I/O. Devices — ADCs, GPIO pins, DACs, barometers — are the concern of LDP-0008 (`pull`/`push`). Platform properties are properties of the CPU, board, or OS _already running the program_: no bus, no board-vendor wiring, no manifest-declared hook per instance. They are target-scoped, present in different subsets on different platforms, and their conformance varies per target — which is exactly why they do not fit LDP-0008's manifest model.

**Goal:** three cooperating surfaces, all target-scoped:

1. **Per-target types** — `linux_properties`, `windows_properties`, `macos_properties`, plus per-board types on MCU (e.g. `nucleo_h743_properties`). Each has fixed fields with fixed types and units; each is the target's full property surface. Only the target's type exists after compilation.
2. **A small portable accessor set** — `platform_uptime()`, `platform_cpu_count()`, `platform_os_name()`, `platform_die_temperature()`, `platform_clock_nominal()`, `platform_clock_actual()`, `platform_is_battery_powered()`. Same name, same return type, on every target; the stdlib normalizes to canonical units and returns `nothing` where the property is unsupported. This is the recommended portable surface.
3. **A per-type reflection function** — `render_linux_properties(p as linux_properties) returns text` etc. Output is RFC 8259–valid JSON (parseable by LDP-0007's `parse_json`), with units carried in `{value, unit}` objects for unit-bearing fields and bare values for dimensionless ones.

**Why per-target type names.** A user who writes `var p as linux_properties` is immediately told that the declaration is target-specific. The type name is the signal. A single `platform_properties` name would invite the mistake of treating target-specific fields as portable; three names make the boundary visible and let the compiler enforce it for free (only one type exists per compilation). The cost is `#target` branching in code that declares the struct directly — which is small, because portable code should use the accessors anyway.

**Why accessors exist alongside the struct.** Most portable code wants a handful of properties — `uptime`, `cpu_count`, `os_name`, and perhaps a frequency or temperature. The accessors give that code a stable, unit-checked, target-independent surface. The struct is the full per-target surface, for target-specific code and for reflection.

**Why JSON reflection.** A single deterministic textual view of "everything this target exposes" is a real diagnostic and testability win. Making that output standard JSON means external tools can read it, and it composes with LDP-0007 without any new format. Units travel as `{value, unit}` objects so the output is self-describing and round-trippable.

**Non-goals.** This proposal does not define a platform-introspection _device_ channel (`pull from uptime` does not parse — see LDP-0008 §1). It does not extend LDP-0007's `json` type. It does not define an "extensible property bag"; if reflection needs to carry vendor-specific fields beyond the per-target type, that is a separate proposal.

---

## Revision history

| Rev | Date       | Summary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --- | ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | 2026-12-11 | Initial draft. Three per-target types (`linux_properties`, `windows_properties`, `macos_properties`, per-board on MCU), per-target fill constructors, seven portable accessors with stdlib-side unit normalization, per-type JSON reflection with `{value, unit}` wrapping for unit-bearing fields, target-scoped types, no common generic type. Dependencies on LDP-0002 (`__lale_read_uptime()`) and LDP-0007 (`json` for parsing reflection output) recorded. O1–O8 opened.                             |
| 2   | 2026-12-11 | Correction pass. Replaced all Rust-style `some(...)` / `none` usages with Lale's optional idiom (`has value` / `has no value` / `value of` / `nothing`), per the user guide's Optional Types section. Fixed in: the §2 illustrative code block, §3.1's `os_name` prose, §5's optionality contract, §11's acceptance table, §12's O3 description. Removed the redundant "Status notes" section at the end of the document (revision history table above already covers the same ground). No design changes. |

---

## 2. Concepts and Design Overview

Three layers, following the same three-layer split as LDP-0008 (language / manifest / hook) applied to platform properties (stdlib-defined type / per-target fill / accessor-normalization):

| Layer           | Who supplies it                     | Responsibility                                                                               |
| --------------- | ----------------------------------- | -------------------------------------------------------------------------------------------- |
| **Type + fill** | The stdlib (desktop), the BSP (MCU) | Declares the target's property struct and a constructor that fills it                        |
| **Accessors**   | The stdlib / BSP, per target        | Normalize a small property set to canonical units, return `nothing` where unsupported        |
| **Reflection**  | The stdlib / BSP, per target        | Serialize the target's struct as RFC-8259-valid JSON, with units in `{value, unit}` wrappers |

The compiler never learns about specific targets or OS APIs. It learns that a value of type `linux_properties` exists (because the stdlib declares it), and it type-checks field access against that struct. Different compilations see different structs.

```lale
// Typical desktop use, portable
var t as u64 in <ns> = platform_uptime()
var cores as u64 = platform_cpu_count()
var temp as f64? = platform_die_temperature()
when temp has value
    warn_hot(value of temp)
end when

// Typical desktop use, target-specific
var p = linux_properties()
var kv as text? = p.kernel_version
when kv has value
    write "kernel {value of kv}"
end when
```

---

## 3. The Per-Target Types

The exact field set of each type is a stdlib-implementation decision, not a proposal decision. The proposal fixes the _shape_: fixed fields with fixed types and units, a small common core, and target-specific extras.

### 3.1 The common core

Three fields exist on **every** type — desktop and MCU — with the same name, type, and unit:

- `uptime as u64 in <ns>` — boot-time counter; LDP-0002 makes this a hard obligation on every target, so it is non-optional.
- `cpu_count as u64` — dimensionless count.
- `os_name as text?` — on desktop the field holds a present `text` value naming the OS (`"Linux"`, `"macOS"`, `"Windows"`); on a real-time MCU it holds a present `text` value naming the RTOS (`"FreeRTOS"` or the platform's own name); on a bare-metal target with a BSP that knows its own name it holds a present `text` value (`"bare-metal"`); where the target does not know, the field is `nothing`.

The common core is a **documented contract**, enforced by the stdlib's per-target test suite (each target's `linux_properties` etc. must declare these three fields with these exact types), not by the type system. Lale v1.0 has no traits or protocol types, so a convention plus tests is the honest minimum. If traits arrive later, formalizing the common core is a small future addition.

### 3.2 Per-target fields (illustrative)

`linux_properties` — representative, not exhaustive:

```lale
type linux_properties
    // common core
    uptime as u64 in <ns>
    cpu_count as u64
    os_name as text?

    // target-specific
    kernel_version as text?
    hostname as text?
    cpu_model as text?
    clock_nominal as u64 in <Hz>?
    clock_actual as u64 in <Hz>?
    die_temperature as f64 in <°C>?
    mem_total as u64 in <B>?
    mem_available as u64 in <B>?
    load_1min as f64?
    load_5min as f64?
    load_15min as f64?
    is_battery_powered as bool?
end type
```

`windows_properties` — same common core, Windows-specific extras:

```lale
type windows_properties
    // common core
    uptime as u64 in <ns>
    cpu_count as u64
    os_name as text?

    // target-specific
    kernel_version as text?
    hostname as text?
    cpu_model as text?
    clock_nominal as u64 in <Hz>?
    clock_actual as u64 in <Hz>?
    die_temperature as f64 in <°C>?
    mem_total as u64 in <B>?
    is_battery_powered as bool?
end type
```

`macos_properties` — same common core, macOS-specific extras:

```lale
type macos_properties
    // common core
    uptime as u64 in <ns>
    cpu_count as u64
    os_name as text?

    // target-specific
    kernel_version as text?
    hostname as text?
    cpu_model as text?
    clock_nominal as u64 in <Hz>?
    clock_actual as u64 in <Hz>?
    die_temperature as f64 in <°C>?
    mem_total as u64 in <B>?
    is_battery_powered as bool?
end type
```

Fields differ between the three targets in ways that are real, not cosmetic: Linux has `load_*` (macOS/Windows do not expose comparable 1/5/15-minute load averages natively), and the _provenance_ of shared fields differs (Windows `clock_nominal` comes from `MaxClockSpeed` in MHz, Linux from `cpufreq/scaling_max_freq` in kHz, macOS from `hw.cpufrequency` in Hz — the stdlib normalizes each to Hz).

**The field set is illustrative.** Implementations choose the exact fields. The proposal fixes: (a) the common core, (b) the pattern of fixed types and units, (c) the convention that unit-bearing fields are normalized to canonical units (`<ns>`, `<Hz>`, `<°C>`, `<B>`) at fill time, so a field's unit never varies by target.

### 3.3 Per-board types on MCU

A board with an SDK (or the BSP) provides a board-named type following the same pattern, e.g.:

```lale
type nucleo_h743_properties
    // common core
    uptime as u64 in <ns>
    cpu_count as u64
    os_name as text?

    // board-specific
    cpu_model as text?
    clock_actual as u64 in <Hz>?
    die_temperature as f64 in <°C>?
    vdd as f64 in <V>?
end type
```

The BSP fills it; the accessors normalize on top of it. The board type is the target's full property surface; the accessors remain the portable surface.

### 3.4 No common generic type

There is **no** `platform_properties` supertype or protocol. A function that wants "some platform's properties" must either use the accessors (portable) or be per-target (branch on `#target`). Cross-target linking is out of scope and documented as such (O6).

This is the deliberate cost of explicit types. It is acceptable because the accessors cover the portable use case, and because a "common type" would either force every target to declare every field (unbounded union — the failure mode the JSON container had) or reintroduce dynamic lookup (runtime cost, no compile-time safety — everything this design rejects).

---

## 4. Fill Layer

Each per-target type has a **fill constructor** with the type's name, returning a filled instance:

```lale
var p = linux_properties()
var q = windows_properties()
var r = macos_properties()
```

Constructor-style naming (`linux_properties()` rather than `get_linux_properties()`) follows Lale's convention for type-named constructors (`text(...)`, `array(...)`). Whether the type/value disambiguation works in a quick probe is O1; the fallback is `get_<type>()`, and the proposal's shape is unchanged either way.

**Fill provenance per target:**

- **Linux (stdlib):** `/proc/uptime`, `/proc/cpuinfo`, `/proc/meminfo`, `/proc/loadavg`, `/sys/devices/system/cpu/cpufreq/`, `/sys/class/hwmon/`, `/sys/class/power_supply/`.
- **Windows (stdlib):** `GetTickCount64` for uptime; `NtQuerySystemInformation` / `GetSystemInfo` for CPU count; `Win32_Processor` / `Win32_ComputerSystem` / `Win32_PerfFormattedData_*` via WMI for the rest.
- **macOS (stdlib):** `sysctl` (`kern.boottime`, `hw.ncpu`, `hw.cpufrequency`, `kern.osrelease`, `kern.hostname`), IOKit for the rest; `powermetrics` (root) for meaningful die temperature if available, `nothing` otherwise.
- **MCU (BSP):** the SDK's native APIs (`HAL_GetTick`, `HAL_RCC_GetHCLKFreq`, the internal temperature channel, etc.).

**Fill contract.** The fill constructor **must** populate every field the target can supply and set unsupported fields to `nothing`. It **must not** invent values. Canonical units are enforced at fill time: `mem_total` is in bytes, `clock_actual` is in Hz, `die_temperature` is in °C, `uptime` is in ns — the stdlib performs the per-target conversions (kHz, MHz, Ki degrees, ticks) before returning.

When the stdlib is excluded (`--stdlib-level=none`), none of these types or constructors exist. On a bare-metal target the user declares their own type and fill, or goes without. Absence at compile time is honest; an empty struct would be worse (it would compile and then silently be empty).

---

## 5. The Accessor Set

Seven accessors, same name and same return type on **every** target — desktop, MCU, bare-metal-plus-BSP:

```lale
fn platform_uptime()             returns u64 in <ns>      // always carries a value; LDP-0002
fn platform_cpu_count()          returns u64              // always carries a value
fn platform_os_name()            returns text?            // nothing if unknown
fn platform_die_temperature()    returns f64 in <°C>?     // nothing if unsupported
fn platform_clock_nominal()      returns u64 in <Hz>?     // nothing if unsupported
fn platform_clock_actual()       returns u64 in <Hz>?     // nothing if unsupported or only nominal is known
fn platform_is_battery_powered() returns bool?            // nothing if unsupported
```

**Normalization contract (normative).** Each accessor returns its value in canonical units, regardless of the target's native unit:

- `platform_uptime()` — ns. If the underlying tick is µs or ms, the stdlib multiplies. `platform_uptime()` is a thin wrapper around `__lale_read_uptime()` (LDP-0002) on targets where that hook is present; on targets where it is not, the stdlib provides an equivalent. Either way, the returned type is `u64 in <ns>`.
- `platform_clock_nominal()` / `platform_clock_actual()` — Hz. Windows reports MHz; Linux cpufreq reports kHz; macOS reports Hz; MCU SDKs often report Hz via HAL. The stdlib normalizes before returning.
- `platform_die_temperature()` — °C. Linux hwmon reports millidegrees Celsius; Windows WMI reports Kelvin or tenths of Kelvin; macOS SMC reports `sp78` (Celsius fixed-point). The stdlib normalizes.

**Optionality contract.** `platform_die_temperature()`, `platform_clock_nominal()`, `platform_clock_actual()`, and `platform_is_battery_powered()` return `nothing` on targets where the property is **unsupported** — not where it is merely unknown at fill time (that is the struct field's job, and the accessor's `nothing` collapses both cases; the struct gives the finer distinction). `platform_uptime()` returns `u64 in <ns>` and `platform_cpu_count()` returns `u64` — both are non-optional by design, so they always carry a value.

**Why the accessor set is small and closed.** Every accessor must be implementable, normalized, and tested on **every** target the stdlib supports. Beyond half a dozen properties this becomes a shadow of the per-target struct, maintained twice. The ceiling is seven; if a target genuinely cannot supply one of these, it returns `nothing` (which is honest — "the platform has no die temperature sensor" is a real answer). If a user needs a property beyond this set, use the struct and `#target`-branch.

**Where the accessors live.** In `std.platform` (or an equivalent module), one implementation per target:

- `std/platform.linux.lale` — provides `platform_uptime()`, …, `platform_is_battery_powered()`.
- `std/platform.windows.lale` — same names, Windows-specific bodies.
- `std.platform.macos.lale` — same names, macOS-specific bodies.
- BSP-supplied module for MCU targets.

The compiler sees seven functions on every target; the bodies differ. Cross-target source uses the accessors and is portable; per-target source can use the struct directly.

---

## 6. The Reflection Function

One per type, named `render_<type>_properties`:

```lale
fn render_linux_properties(p as linux_properties) returns text
fn render_windows_properties(p as windows_properties) returns text
fn render_macos_properties(p as macos_properties) returns text
```

**Output format (normative).**

1. The output is **RFC 8259–valid JSON** — parseable by LDP-0007's `parse_json`. No comments, no trailing commas, no non-JSON extensions.
2. **Dimensionless fields** (no unit: `cpu_count`, `os_name`, `hostname`, `load_*`, `is_battery_powered`) are emitted as bare JSON values:

   ```json
   "cpu_count": 8,
   "os_name": "Linux",
   "load_1min": 0.42,
   "is_battery_powered": true
   ```

3. **Unit-bearing fields** (`uptime`, `clock_*`, `die_temperature`, `mem_*`, `vdd`) are emitted as `{value, unit}` objects:

   ```json
   "uptime": {"value": 1234567890123, "unit": "ns"},
   "die_temperature": {"value": 42.5, "unit": "°C"},
   "clock_actual": {"value": 2400000000, "unit": "Hz"}
   ```

4. **Unit strings match Lale's unit spelling exactly:** `"ns"`, `"Hz"`, `"°C"`, `"B"`, `"V"`, etc. (The degree sign is already discussed in LDP-0007 O9 as an editorial concern; the reflection output uses Lale's spelling consistently.)
5. **Fields whose value is `nothing` are omitted** from the output. This keeps the reflection minimal and parseable without null-handling for every optional field. The schema is per-target, so "field absent from output" unambiguously means "field is `nothing`" for a reader who knows the type.
6. **Field order is source order** of the type declaration (readers who want canonical bytes sort on their side; LDP-0007 §5.2's determinism contract is about the JSON values it renders, not about `render_linux_properties`'s field order, which is fixed by the type declaration).
7. **Determinism:** the same `linux_properties` value renders byte-identically across runs. Floating-point fields use the same shortest-round-trip formatting as LDP-0007 §5.2 (Ryu, `-0` for negative zero, etc.), so `render_linux_properties` output composes with `parse_json` without precision loss beyond what `f64` already imposes.

**Example output** (Linux):

```json
{
  "uptime": { "value": 1234567890123, "unit": "ns" },
  "cpu_count": 8,
  "os_name": "Linux",
  "kernel_version": "6.5.0-27-generic",
  "hostname": "dev-box",
  "cpu_model": "AMD Ryzen 7 7700X 8-Core Processor",
  "clock_nominal": { "value": 4500000000, "unit": "Hz" },
  "clock_actual": { "value": 2400000000, "unit": "Hz" },
  "die_temperature": { "value": 42.5, "unit": "°C" },
  "mem_total": { "value": 33874984960, "unit": "B" },
  "mem_available": { "value": 21518303232, "unit": "B" },
  "load_1min": 0.42,
  "load_5min": 0.31,
  "load_15min": 0.28,
  "is_battery_powered": false
}
```

The output is self-describing: every numeric field's unit is explicit; the structure is the type's structure; a downstream consumer (including `parse_json` in the same program, or an external tool) can read it without a schema.

**Why `{value, unit}` for unit-bearing fields.** Three alternatives were considered (§9): unit-in-key (`"die_temperature_°C": 42.5`), number-as-string (`"die_temperature": "42.5 °C"`), and no units at all. `{value, unit}` wins on: (a) keeping the key pure (matching how every OS source exposes properties — see the discussion of OS unit conventions in §7), (b) keeping the value numeric (parseable without string surgery), (c) making the unit discoverable without pre-knowledge of the type, (d) requiring no format extension — it is plain JSON. The verbosity is acceptable because reflection is a diagnostic path, not the hot read path.

**Parser-side note.** `parse_json` on the output yields a `json` value whose `uptime` field is `object({...})`, not `number(...)` — because the field is a `{value, unit}` object. A consumer who wants the numeric value parses that object the same way it parses any JSON object. This is by design; the reflection output is meant for humans and generic tools, not for a typed re-parser that expects flat numbers. Programs that want a typed re-read use the struct, not the reflection.

---

## 7. Scope and Target-Scoping

**Scope: stdlib.** This proposal is stdlib-scoped, not language-scoped. It does not touch `lale.pest`, and it does not add IR types, lowering, or builtin keywords. The `platform_uptime()` accessor wraps LDP-0002's `__lale_read_uptime()` (a raw hook that already exists). The per-target types are ordinary stdlib types.

**Target-scoped types.** `linux_properties` exists only in a Linux compilation. `windows_properties` exists only in a Windows compilation. This is documented as a language property (types are target-scoped per compilation), not a special mechanism. A program compiled for Linux has no `windows_properties` in scope; referring to it is an ordinary undefined-type error.

**Cross-target linking.** Out of scope. A binary compiled for Linux and a library compiled for Windows do not exchange `*_properties` values across the link boundary; they cannot, because the types differ. Cross-target communication (e.g. an app reading a remote machine's reflection output) is done through JSON text, which is what the reflection function is for.

**`--stdlib-level=none`.** None of the three desktop types, none of the accessors, none of the reflection functions exist. `__lale_read_uptime()` remains (LDP-0002), and remains the only way to reach the boot-time counter. This is honest: a target that opts out of the stdlib opts out of the stdlib's platform introspection.

**MCU with SDK.** The BSP supplies a board-named type (e.g. `nucleo_h743_properties`) and its fill. The BSP also supplies the seven accessors, normalized and returning `nothing` for unsupported properties. On an MCU with no OS, `platform_os_name()` returns a present `text` value (`"bare-metal"` or `"<rtos-name>"`) or `nothing`, per the BSP's knowledge. `platform_is_battery_powered()` returns `nothing` unless the board knows.

---

## 8. Relation to Other Concepts

- **LDP-0002 (`__lale_read_uptime()`).** Unchanged. `platform_uptime()` returns `u64 in <ns>`; its implementation on targets that have `__lale_read_uptime()` is a thin wrapper around it. The raw hook remains the way to reach the boot-time counter at `--stdlib-level=none`, and the way LDP-0008's hooks fill `sensor_reading.uptime` / `actuator_response.uptime` (§6 of that proposal). No new primitive is required.
- **LDP-0005 (`lexicon`).** Not used by this proposal. Platform properties are a heterogeneous, fixed-schema record — exactly the case LDP-0005's §2.1 decision table assigns to `type`, not `lexicon`. The reflection output is JSON, not a lexicon.
- **LDP-0007 (`json`).** The reflection output is RFC 8259–valid JSON, parseable by `parse_json`, renderable-compatible with `render_json`'s formatting conventions (number format, string escaping). The proposal does not extend `json`; the `{value, unit}` object shape is ordinary JSON, requiring no new variant. LDP-0007 is otherwise untouched.
- **LDP-0008 (`pull`/`push`).** Separate concern. `pull`/`push` covers device I/O; this proposal covers platform introspection. `pull from uptime` does not parse (LDP-0008 §1) — `platform_uptime()` is the correct spelling. LDP-0008's hooks fill `.uptime` from `__lale_read_uptime()`; this proposal's accessor is independent of that path.
- **The error stack.** Accessors do not append to the error stack. A property that is unsupported is `nothing` — an ordinary absent value, not an error. A property that the OS reports as failing at fill time (e.g. sysfs read fails) is also `nothing`; the accessor's job is to describe the platform, not to log its problems. Diagnostics for failure cases are a fill-layer concern (the stdlib may log to the platform's own logging on desktop; the MCU BSP similarly).
- **Units.** Canonical: `<ns>`, `<Hz>`, `<°C>`, `<B>`, `<V>`. The struct fields and the accessors both use these units; no field's unit varies by target. This is the contract that makes cross-target code unit-checked even when it uses the struct directly (via the common core and any explicitly-branched target-specific fields).

---

## 9. Alternatives Considered

| Alternative                                                                              | Rejected because                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| ---------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Single `platform_properties` type name, per-target structure selected by `#target`**   | Hides the type divergence rather than exposing it. The name would look portable; target-specific fields would compile-fail on the "wrong" target with a confusing message. Three names make the divergence visible at the declaration site.                                                                                                                                                                                                                                         |
| **JSON container (`lexicon of text to json`) filled per target**                         | Loses units (JSON has no unit variant), loses precision (`uptime` in `f64` overflows exactness after ~104 days; LDP-0007's `number(f64)` is the only numeric variant), loses compile-time field-existence checking (unknown key is a runtime `nothing`, not a compile error), and depends on LDP-0003 + LDP-0005 + LDP-0007 landing before it can ship. The reflection function _is_ a JSON consumer of the typed data; the JSON container is the reflection view, not the storage. |
| **Unit-in-key (`"die_temperature_°C": 42.5`)**                                           | Pollutes the key with data that no OS source puts there: `/sys/class/hwmon/hwmon0/temp1_input`, `hw.cpufrequency`, `Win32_Processor.CurrentClockSpeed` are all bare names; the unit is documented separately. Cross-platform code that writes `"die_temperature" in props` would break on a spelling change.                                                                                                                                                                        |
| **Number-as-string (`"die_temperature": "42.5 °C"`)**                                    | Loses numeric type in the JSON value; every consumer must parse the string. `{value, unit}` keeps the number numeric.                                                                                                                                                                                                                                                                                                                                                               |
| **No units in reflection output**                                                        | The output would be ambiguous: `"clock_actual": 2400000000` — Hz? MHz? kHz? No way to know without external knowledge. The units are the point.                                                                                                                                                                                                                                                                                                                                     |
| **Uniform wrapping for all fields (`"os_name": {"value": "Linux", "unit": null}`)**      | Overkill for dimensionless fields; the vast majority of uses are strings, bools, counts, and load averages, none of which have a meaningful unit. Bare-for-dimensionless is more idiomatic and more readable; generic consumers who need uniform wrapping can normalise on their side.                                                                                                                                                                                              |
| **`as` operator for reflection (`p as text`)**                                           | Same reasoning as LDP-0007 §5.2: `as` is the total, compile-time-checked conversion mechanism; structured serialisation is library logic. `render_linux_properties(p)` keeps `as` clean.                                                                                                                                                                                                                                                                                            |
| **Common `platform_properties` supertype or protocol**                                   | Lale v1.0 has no traits or protocol types. The common core (uptime, cpu_count, os_name) is enforced by stdlib per-target tests, not by the type system. Formalising this later is a small addition if traits land.                                                                                                                                                                                                                                                                  |
| **Dedicated accessors per field (`platform_mem_total()`, `platform_load_1min()`, etc.)** | Would make the accessor set a mirror of the struct, maintained twice. The small, closed set of seven covers the portable use case; everything else goes through the struct and `#target`.                                                                                                                                                                                                                                                                                           |
| **Runtime registry / `platform_extension(name)` for vendor-specific fields**             | Out of scope. If a vendor needs properties beyond the per-target type, that is a separate proposal (likely a lexicon of `json`, or another typed struct per vendor). This proposal does not constrain that future design except by occupying the accessor names.                                                                                                                                                                                                                    |
| **`uptime` via `pull from uptime` (LDP-0008 channel kind)**                              | Rejected in LDP-0008 Revision 8 (§1, §2): platform-introspection values are not device channels. `platform_uptime()` is the accessor; `__lale_read_uptime()` is the raw hook.                                                                                                                                                                                                                                                                                                       |
| **Bare-metal with no BSP gets an empty struct**                                          | Rejected. An empty struct would compile and then be silently empty. Absence at compile time is honest.                                                                                                                                                                                                                                                                                                                                                                              |
| **Fill constructors named `get_<type>()`**                                               | Rejected if `linux_properties()` (type-name constructor) works — it matches Lale's existing convention. The fallback is `get_linux_properties()` if type/value disambiguation fails (O1).                                                                                                                                                                                                                                                                                           |
| **Cross-target `platform_properties` protocol**                                          | Same as "common supertype" above: not in Lale v1.0.                                                                                                                                                                                                                                                                                                                                                                                                                                 |

---

## 10. Consequences

- **Platform introspection is statically typed, unit-correct, and target-honest.** A program that reads `p.die_temperature` on Linux gets `f64 in <°C>?`; on Windows the same field (with the same type) is available through `windows_properties`; on an MCU without a temperature sensor, the field is `nothing`, and the accessor returns `nothing`. There is no path by which a program reads a temperature and gets a non-temperature.
- **Portable code uses the accessors.** Seven functions, one name each, same return type on every target. This is the recommended portable surface, documented as such. It is also the escape hatch for code that doesn't want to `#target`-branch.
- **Target-specific code uses the struct.** `linux_properties()` gives the full Linux surface; `windows_properties()` the Windows surface; the BSP type gives the board surface. The type name is the portability signal.
- **The reflection function gives one diagnostic view per target.** `render_linux_properties(p)` outputs RFC-8259-valid JSON with units in `{value, unit}` objects. Downstream tools (including `parse_json` in the same program) can read it without a schema. Golden-file tests are straightforward.
- **The proposal ships independently.** It depends only on LDP-0002 (`__lale_read_uptime()`, already landed) and LDP-0007 (`json`, for parsing reflection output — but the reflection function itself only _emits_ JSON text, which is just `text`, so `parse_json` is only needed by the _consumer_, not by the producer). LDP-0003 and LDP-0005 are not dependencies of this proposal; the reflection output is plain text, not `json` values.
- **The accessor set is a design commitment.** Seven functions, each implemented, normalized, and tested per target. This is the real maintenance cost. It is bounded by the ceiling in §5 and is the price of a stable portable surface.
- **The common core is convention-enforced, not type-enforced.** Stdlib per-target tests verify that `linux_properties`, `windows_properties`, `macos_properties` (and BSP types) declare `uptime`, `cpu_count`, `os_name` with the expected types. This is the honest v1.0 answer; traits would formalise it later.
- **Cross-target linking is out of scope.** Documented as a language property: types are target-scoped, and cross-target exchange goes through the reflection output's JSON text.
- **`--stdlib-level=none` has no platform introspection.** `__lale_read_uptime()` remains; everything else is absent at compile time. This is honest, not a gap.
- **Documentation.** `lale.md` gains the three desktop types (as target-scoped), the seven accessors (with normalization contract), and the reflection functions. `stdlib.md` gains the per-target module pages and the OS-source mapping. `ARCHITECTURE.md` gains the type-registration note that types are target-scoped (this is already true of `text`, `binary`, etc., but worth stating explicitly for `*_properties` types).

---

## 11. Acceptance Criteria

| Requirement                                                                                                                                        | Verification                             |
| -------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------- |
| In a Linux compilation, `linux_properties` is defined; `windows_properties` and `macos_properties` are undefined                                   | type-checker test                        |
| In a Windows compilation, `windows_properties` is defined; `linux_properties` and `macos_properties` are undefined                                 | type-checker test                        |
| In a macOS compilation, `macos_properties` is defined; `linux_properties` and `windows_properties` are undefined                                   | type-checker test                        |
| `linux_properties()` returns a filled instance; `p.uptime` is `u64 in <ns>`; `p.cpu_count` is `u64`; `p.os_name` is `text?`                        | type-checker + runtime test              |
| Same for `windows_properties()`, `macos_properties()`, and BSP-supplied types                                                                      | type-checker + runtime test              |
| The common core (`uptime as u64 in <ns>`, `cpu_count as u64`, `os_name as text?`) exists on every target type, enforced by the stdlib test suite   | stdlib per-target test                   |
| All seven accessors exist on every target with the same name and return type                                                                       | type-checker test (per target)           |
| `platform_uptime()` returns `u64 in <ns>`; on targets with `__lale_read_uptime()`, it agrees with the raw hook at the same call                    | runtime equivalence test                 |
| `platform_clock_nominal()` / `platform_clock_actual()` return `u64 in <Hz>?` — normalized from the target's native unit (kHz, MHz, Hz)             | runtime test (per target)                |
| `platform_die_temperature()` returns `f64 in <°C>?` — normalized from the target's native unit (m°C, K, tenths of K, °C)                           | runtime test (per target)                |
| `platform_die_temperature()` returns `nothing` on targets that do not supply it                                                                    | runtime test (target without sensor)     |
| `platform_os_name()` returns a present `text` value on desktop; on MCU returns a present `text` value or `nothing` per the BSP                     | runtime test                             |
| `platform_cpu_count()` returns `u64` (non-optional) on every target                                                                                | runtime test                             |
| `render_linux_properties(p)` outputs RFC-8259-valid JSON parseable by `parse_json`                                                                 | integration test                         |
| Unit-bearing fields are emitted as `{value, unit}` objects with unit strings matching Lale's spelling (`"ns"`, `"Hz"`, `"°C"`, `"B"`, `"V"`)       | format test                              |
| Dimensionless fields are emitted as bare JSON values                                                                                               | format test                              |
| Fields whose value is `nothing` are omitted from the output                                                                                        | format test                              |
| Reflection output is deterministic: same value, same bytes across runs                                                                             | golden-file test                         |
| Reflection output round-trips through `parse_json` without loss of the numeric values (beyond `f64` limits)                                        | integration test                         |
| `render_linux_properties` exists only in a Linux compilation; `render_windows_properties` only in Windows; `render_macos_properties` only in macOS | type-checker test                        |
| With `--stdlib-level=none`, none of the `*_properties` types, accessors, or reflection functions exist; `__lale_read_uptime()` still works         | build test                               |
| A cross-target linking attempt (Linux-compiled binary + Windows-compiled library) fails with a type-not-found error for the `*_properties` types   | integration test (documented limitation) |

---

## 12. Open Points

| #   | Open point                                                                                                                                                                                                                                           | State                                                                                                                                                                                                                                                                                              |
| --- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| O1  | Fill constructor naming: `linux_properties()` (type-name constructor, Lale convention) vs. `get_linux_properties()` (fallback if type/value disambiguation fails in a probe)                                                                         | Open — pending a quick disambiguation probe. The proposal's shape is unchanged either way.                                                                                                                                                                                                         |
| O2  | Exact field set per target type                                                                                                                                                                                                                      | Open — implementation decision; the proposal fixes the shape (common core + fixed types/units) and leaves the extras to the stdlib maintainers, with `linux_properties` (load averages), `windows_properties` (no load averages), `macos_properties` (no load averages) as the illustrative split. |
| O3  | Whether `platform_clock_actual()` returning `nothing` should be distinguishable from `platform_clock_nominal()` returning a present value at the accessor level — i.e., should there be a third accessor `platform_clock_is_dynamic() returns bool?` | Open — recommended: no (keep the accessor set at seven). The distinction is available through the struct fields on each target; the accessor collapses it to `nothing` for portability. If real demand appears, a sibling accessor is easy to add.                                                 |
| O4  | Whether `platform_uptime()` on a target with no `__lale_read_uptime()` (some MCU BSPs) returns `nothing` or is a compile error                                                                                                                       | Open — recommended: the BSP must provide `platform_uptime()`; a target without a boot-time counter cannot meaningfully run Lale, so this is a BSP-obligation, not an optional property.                                                                                                            |
| O5  | Reflection field order: source-declaration order (recommended) vs. alphabetical or some other canonical order                                                                                                                                        | Open — recommended: source-declaration order; a consumer needing a canonical order sorts on its side.                                                                                                                                                                                              |
| O6  | Cross-target linking semantics and diagnostics                                                                                                                                                                                                       | Open — out of scope; documented as a language property (types are target-scoped). Diagnostic wording to be decided at implementation.                                                                                                                                                              |
| O7  | `--stdlib-level=none` policy for the accessors                                                                                                                                                                                                       | Open — recommended: none exist, as stated in §7. Alternative: accessors are provided as `__lale_*` hooks so they exist at stdlib-none. The recommendation preserves the stdlib-vs-raw-hook split that LDP-0002 established.                                                                        |
| O8  | MCU BSP naming convention (`nucleo_h743_properties`, `hal_properties`, etc.)                                                                                                                                                                         | Open — convention to be documented in the BSP-authoring guide, not fixed by this proposal.                                                                                                                                                                                                         |
