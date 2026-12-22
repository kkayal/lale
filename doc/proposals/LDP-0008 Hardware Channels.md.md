---
number: LDP-0008
title: "Hardware Channels: `pull`, `push`, and Manifests"
status: draft
scope: language
milestone: TBD # see O6
author: Kağan Kayal
decided-by: null
created: 2026-12-09
revision: 9
decided: null
implemented: null
supersedes: null
superseded-by: null
docs-touched:
  - lale.pest
  - doc/lale.md
  - doc/ABI_SPECIFICATION.md
  - doc/ARCHITECTURE.md
  - src/builtins/builtins.lale
  - AGENTS.md
impl-ref: null # not yet implemented
---

# Hardware Channels: `pull`, `push`, and Manifests

> **Terminology:** Terms in this record follow the [Lale Terminology](../terminology.md) guide, the project’s terminology standard for Lale documents. For an illustrated explanation of the lower-level terms used here — variable, binding, storage slot, descriptor, reference, copy, and move — read it. The terminology guide is non-normative for language rules; this record defines the rules.

## 1. Objective

Give Lale a uniform, honest syntax for reading from and writing to hardware and platform services — an ADC input, a GPIO pin, a DAC output, a barometer — instead of forcing every access through an opaque function call.

**Goal:** two keywords and one declaration construct:

- `pull` — an expression that reads a channel and returns a **`sensor_reading`** envelope (metadata plus the reading): `var r = pull from adc 1`
- `push` — an expression that writes a channel and returns an **`actuator_response`** envelope: `push true to pin 1`, or `var r = push true to pin 1`
- `manifest … end manifest` — a Lale-syntax declaration that binds channel names and instance ids to platform hook functions.

The keywords do not reserve words. `pull` and `push` are only keywords where the grammar expects them; `var pull = 3` remains a valid definition of a variable named `pull`, exactly as `read`, `write`, and `release` are ordinary identifiers outside their statement positions today.

**Why this verb pair.** `pull`/`push` is an English antonym pair — a stable one — and it produces matched particles at both call site and manifest: _pull from_ a source, _push to_ a destination. The whole channel vocabulary reduces to one concept: transfers have a direction, and the direction is spelled the same way in application code and in the manifest. No other candidate pair achieves this consistently (see O13 and §9); alternatives like `fetch`/`push` are not antonyms and leave the call site asymmetric (`fetch adc 1` with no particle vs. `push … to`), and pairs like `get`/`set` either invert the value-first grammar or fail the manifest position.

**Why keywords at all.** A bare identifier on the right-hand side (`var up = uptime`) cannot tell a reader whether it names a computation or a hardware read. `pull` and `push` make every input/output access visible in the source text, continuing the language's existing honesty markers (`unsafe`, `ref`, `copy`, `import fn signature`). The keyword position also creates a namespace selector without reserving names: after `pull from` (or `push … to`), only channel names parse, so `pin1`, `adc`, and `dac` remain free as variable names everywhere else, and a local `var pin1 = 5` can never conflict with a channel.

**Why envelopes in both directions.** Every transfer has completion metadata — when it finished, whether it succeeded — that the platform knows for free under the blocking contract (§5.3). Surfacing that metadata uniformly (a `sensor_reading` for `pull`, an `actuator_response` for `push`) is what makes command logging trivial, what gives parameter-validation failures a home (§3.4, §5.5), and what enforces the invariant that _a failed transfer never looks like a successful one_. The two envelopes are **similar but different**: both carry the same mandatory completion metadata (`uptime`, `success`) and the same optional diagnostic (`error_code`); only the `pull` envelope carries the reading itself (`validity`, `value`). The fire-and-forget idiom is preserved: a bare `push …` on its own line discards its response warning-free.

**Scope: device transfers, not platform introspection.** This proposal covers **devices**: things a board vendor wired up and a manifest declares. Values that are properties of the platform _you are already running on_ — the boot-time counter (`uptime`), CPU clock frequency, CPU die temperature — are **not** channels in this proposal. They have no device, no bus, no board-vendor wiring, and their existence and fidelity vary per target in ways that device manifests do not model well. They are the concern of a **separate, independent proposal** (a platform-introspection mechanism, likely alongside LDP-0005's `lexicon` container), which will define how such values are declared, how their conformance levels are recorded, and how they are read. Until that proposal lands, `uptime` remains available through LDP-0002's raw hook `__lale_read_uptime()` exactly as it is today. The _completion timestamp_ that envelopes carry (`sensor_reading.uptime`, `actuator_response.uptime`) is independent of that question — it is a field the hook fills from the platform's boot-time clock, whether or not `uptime` is ever exposed as a channel.

**The bridge problem.** Hardware is board-specific; the language is not. This proposal separates the concerns into three layers:

| Layer        | Supplied by                     | Responsibility                                                                                                     |
| ------------ | ------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **Language** | The Lale compiler               | Parses `pull`/`push`, resolves them against a manifest, type- and unit-checks parameters, emits hook calls         |
| **Manifest** | The board vendor or the project | Declares channel kinds, instances, parameters, and the hook symbol each binds to                                   |
| **Hook**     | The SDK, BSP, or OS             | Implements the transfer itself and constructs the response envelope (the `import fn` body, as for `__lale_malloc`) |

The compiler never learns about specific boards. A program compiles against a manifest; the manifest names hooks; the hooks are the platform's problem — the same three-way split as `builtins.lale` ↔ `core.lale` ↔ OS used by `__lale_read_uptime()` (LDP-0002), one level down.

---

## Revision history

| Rev | Date       | Summary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| --- | ---------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | 2026-12-09 | Initial draft, from the design discussion following LDP-0002's review. Introduced the channel-keyword direction: `fetch`/`push` keywords (positional, non-reserved), `manifest … end manifest`, the kind/instance model, 1-based anonymous ids, named-parameter enforcement, manifest-as-Lale-syntax, the blocking contract, implied hook signatures, and per-instance ABI symbols. O1–O13 opened.                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 2   | 2026-12-09 | Open points expanded from design review: O1 (push as expression returning a response), O2 (mixed parameter checking), O3 (multi-controller namespaces), O5 (envelope failures), O9 (standardized push response). New O10 (reading envelope), O11 (further universal channels), O12 (raw vs. engineering values), O13 (keyword review). Body intentionally unchanged.                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 3   | 2026-12-09 | O10 records draft types (`sensor_reading`, `raw_value`) and adopts a field-optionality model: `uptime` and `success` mandatory; `validity`, `value`, `error_code` optional. O9 aligned. Body unchanged.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 4   | 2026-12-10 | Blocking rule decided and moved to the body (§5.3); async/threading arrive later as mechanisms above the primitives. Constants-only parameter restriction rejected: §3.4 rewritten as layered checking (compile time for types, units, presence, and constant values; runtime for dynamic values, reported through the envelope). §6, §8, §9, §10, §11, §12 updated; O2 resolved-in-direction. New example §8.6.                                                                                                                                                                                                                                                                                                                                                                                                   |
| 5   | 2026-12-10 | `push` becomes an expression returning `actuator_response` (§5.2, §5.2.1): mandatory `uptime` and `success`, optional `error_code`; discarding the response warning-free preserves fire-and-forget. Grammar `push_stmt` → `push_expr`. §5.5, §6, §8.4, §8.7, §9, §10, §11, §12 updated. O1 and O9 resolved; O14 (auto-injection into the error stack) and O15 (evaluation order) opened.                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 6   | 2026-12-10 | Fetch side symmetrically returns `sensor_reading` (§5.1, §5.1.1): mandatory `uptime`/`success`, optional `error_code`/`validity`/`value`; `validity` and `value` are fetch-only, making the two envelopes similar but different. All examples rewritten to unwrap `.value` / read `.uptime`. §6 hooks return envelopes; §7 builtin `uptime` adapter noted. §10 gains "raw return" rejected alternative; §11 gains reading-ergonomics bullet. O10 resolved-in-shape; O16 (ergonomic `.value` access) and O17 (`uptime` hook adaptation) opened.                                                                                                                                                                                                                                                                     |
| 7   | 2026-12-10 | Verb pair renamed `fetch`/`push` → `pull`/`push` (English antonym, matched particles); the pull expression now requires the `from` particle, closing the call-site symmetry gap with `push … to`. Title, §1–§13, examples, error messages, and hook names updated; grammar `pull_expr` gains `kw_from`. §10 gains three rejected verb-pair alternatives (`fetch`/`push`, `get`/`set`, other survey pairs). O13 resolved with the full survey. §11 gains the syntactic-symmetry bullet; §12 gains the mandatory-`from` parse criterion.                                                                                                                                                                                                                                                                             |
| 8   | 2026-12-10 | **`uptime` removed as a channel kind.** Platform-introspection values (`uptime`, clock frequency, temperature) are the concern of a separate proposal; §1 gains a scope paragraph, §7 (Universal Channels) is deleted, §6 loses the `pull from uptime` lowering and the O17 paragraph, §8.2's deadline loop falls back to `__lale_read_uptime()`, §9's LDP-0002 bullet rewritten, §10's uptime-channel bullet dropped, §11 loses the universal-kind bullet, §12 loses the `pull from uptime` criterion. The `.uptime` _field_ on envelopes stays (completion timestamp, filled by the hook from `__lale_read_uptime()`). §10's uptime-flavoured rejected alternatives keep their historical value; note added. O11 marked moved; O17 marked not applicable. Cross-references renumbered: old §8–§13 become §7–§12. |
| 9   | 2026-12-11 | Added the original Raspberry Pi Pico (RP2040) as the reference board and replaced the Nucleo H743 manifest. Added a meaningful ADC `averaging` parameter; rewrote the main examples to use channels present in the Pico manifest; retained DAC and barometer use cases in an explicitly non-Pico extension subsection. Updated parameter examples and lowering/signature examples to match the Pico manifest.                                                                                                                                                                                                                                                                                                                                                                                                      |

---

## 2. Concepts: Kinds and Instances

A channel is identified by a **kind** (the _type of thing_: `adc`, `pin`, `barometer`, `dac`) and an optional **instance id** (a 1-based ordinal distinguishing devices of the same kind):

```lale
var r1 = pull from adc 1          // kind adc, instance 1
var r2 = pull from adc 2          // kind adc, instance 2
var r3 = pull from pin 1          // kind pin, instance 1
// On a board with a single-instance barometer extension: pull from barometer
```

**Instance id rules.**

1. Ids are 1-based, matching Lale arrays.
2. Omitting the id is valid **iff** the kind declares exactly one instance; it then means instance 1.
3. Omitting the id for a multi-instance kind is a **compile error** that lists the declared instances.
4. Referring to an undeclared kind or instance is a **compile error** that lists the known kinds: `Unknown pull source 'button_a'. Known sources on the reference Pico target: adc, pin, led.`

**Kinds name devices, not platform properties.** A kind describes a device the board provides — an ADC channel, a GPIO pin, a DAC output, a barometer — declared in a manifest (§4). Properties of the platform itself (the boot-time counter, CPU clock frequency, CPU die temperature) are **not kinds**; see §1's scope paragraph. A board-specific `counter` kind _may_ exist for a hardware timer peripheral, but it is a device (a timer you can read), not a synonym for "the platform's uptime clock", and it does not replace `__lale_read_uptime()` (LDP-0002). Applications that want the boot-time clock call `__lale_read_uptime()` directly until the future platform-introspection proposal provides a nicer spelling.

---

## 3. Syntax

### 3.1 Grammar additions

All additions follow the existing word-boundary-guard convention (`!identifier_continue`), which is what keeps the keywords non-reserved:

```pest
kw_pull      = _{ "pull" ~ !identifier_continue }
kw_push      = _{ "push" ~ !identifier_continue }
kw_to        = _{ "to" ~ !identifier_continue }
kw_from      = _{ "from" ~ !identifier_continue }
kw_manifest  = _{ "manifest" ~ !identifier_continue }
kw_kind      = _{ "kind" ~ !identifier_continue }
kw_end_kind  = _{ "end kind" ~ !identifier_continue }
kw_parameter = _{ "parameter" ~ !identifier_continue }
```

Expressions and statements:

```pest
// The instance id: anonymous ("adc 1") or spelled out ("adc id=1").
channel_id  = { u_int | ("id" ~ os ~ "=" ~ os ~ u_int) }

// A named, typed call-site parameter. Checked against the manifest declaration.
named_param = { single_identifier ~ os ~ "=" ~ os ~ expression }

// A channel reference used by pull and push:
//   adc            single-instance kind
//   adc 1          anonymous id
//   adc id=1       spelled-out id
//   adc 1, averaging=true  id plus named parameters
channel_ref = { single_identifier ~ (ms_ln ~ channel_id)? ~
                (os_ln ~ "," ~ os_ln ~ named_param)* }

// Reading: an expression returning a sensor_reading (§5.1.1).
// The `from` particle mirrors push's `to`, so the two verbs read as English
// (pull from a source, push to a destination) and the call site matches the
// manifest (pull 1 from hook, push 1 to hook).
//   var r = pull from adc 1             // no parameters
//   var r = pull from adc 1, averaging=true // parameters
// The result is a struct, so it composes with operators only where the struct's
// shape allows; `pull from adc 1 + 5 <mV>` is a type error (sensor_reading + a
// unit-typed value), not a numeric addition on the reading itself.
pull_expr   = { kw_pull ~ ms_ln ~ kw_from ~ ms_ln ~ channel_ref }  // added to primary

// Writing: also an expression (§5.2), returning an actuator_response.
//   push true to pin 1                      // statement position; response discarded
//   var r = push true to pin 1              // response bound
// A bare `push ...` on its own line is an ordinary expression statement; no
// separate push_stmt rule is needed. The enclosing statement carries the
// statement_comments and info; the expression itself does not.
push_expr   = { kw_push ~ ms_ln ~ expression ~ ms_ln ~ kw_to ~ ms_ln ~ channel_ref } // added to primary
```

Declarations:

```pest
// One parameter of a kind: type, unit, and optional default.
kind_param = { statement_comments ~ kw_parameter ~ ms_ln ~ single_identifier ~ ms_ln ~
               kw_as ~ ms_ln ~ type_name ~ (ms_ln ~ kw_in ~ ms_ln ~ unit)? ~
               (ms_ln ~ "=" ~ ms_ln ~ expression)? }

// One instance binding. `from` = reads originate here; `to` = writes go there.
kind_binding_pull  = { statement_comments ~ kw_pull ~ ms_ln ~ u_int ~
                      ms_ln ~ kw_from ~ ms_ln ~ qualified_identifier }
kind_binding_push  = { statement_comments ~ kw_push ~ ms_ln ~ u_int ~
                      ms_ln ~ kw_to ~ ms_ln ~ qualified_identifier }

kind_def  = { statement_comments ~ kw_kind ~ ms_ln ~ single_identifier ~
              ms_ln ~ kw_as ~ ms_ln ~ type_name ~ (ms_ln ~ kw_in ~ ms_ln ~ unit)? ~
              ( kind_param | kind_binding_pull | kind_binding_push )* ~
              ms_ln ~ kw_end_kind ~ (info)? }

manifest_def = { statement_comments ~ (kw_export ~ ms_ln)? ~ kw_manifest ~ ms_ln ~
                 single_identifier ~ ms_ln ~ kind_def ~ (sd ~ kind_def)* ~
                 ms_ln ~ "end manifest" ~ (info)? }             // added to var_and_declaration_statement
```

### 3.2 Non-reservation and ordered choice

Because Lale's grammar disambiguates by position, not by reserved words:

- `var pull = 3` parses as a normal definition; in expression position `pull_expr` requires whitespace, the `from` keyword, and a channel name, so a bare `pull` backtracks to `single_identifier` (the same mechanism `neg_op` uses to keep `-5` a literal).
- `var push = 5`, `var kind = 3`, `var manifest = 1` are all valid variable names.
- `push` followed by an expression, `to`, and a channel reference parses as `push_expr`. `push = x` backtracks to a normal identifier (assignment), because `= x` is not an expression; `push` alone is a bare identifier. Both fail loudly if actually malformed rather than silently doing something else.
- The statement vs. expression split for `push` is therefore not a grammar distinction: `push true to pin 1` on its own line is an expression statement, and `var r = push true to pin 1` is a definition whose initializer is a push expression. The `statement_comments` and `info` a reader sees on a push statement belong to the enclosing expression statement, not to the push expression.

### 3.3 Parameter syntax

The instance id is the **only parameter that may be written anonymously**; both `pull from adc 1` and `pull from adc id=1` are valid. Every other parameter **must be named**:

```lale
var r1 = pull from adc 1, averaging=true        // anonymous id + named parameter
var r2 = pull from adc id=1, averaging=false    // fully spelled out
```

Named parameters compose with surrounding expressions unambiguously (`os_ln ~ "," ~ os_ln ~ named_param` is not valid as a Lale argument list, so `f(pull from adc 1, averaging=true, 5)` parses in exactly one way). Call-site parameters may appear in any order after the id; a parameter written twice is a compile error; a parameter **without a manifest default must be supplied at every call site**; a supplied value overrides the default **for that call only**.

### 3.4 Parameter values: checked at compile time where provable, at runtime otherwise

Call-site parameter expressions may be **arbitrary expressions** of the declared type and unit:

```lale
var averaging_enabled as bool = read_averaging_setting()
var r1 = pull from adc 1, averaging=averaging_enabled // dynamic value: validated at runtime
var r2 = pull from adc 1, averaging=true             // constant value: validated at compile time
```

The compiler checks everything it can prove statically:

1. **Type and unit** of the expression against the manifest declaration — always.
2. **Presence and uniqueness** — a parameter without a manifest default must be supplied at every call site; a parameter written twice is a compile error.
3. **The value of compile-time constants** — a literal (or constant-folded) value is checked against the declared default, allowed set (O4), and range; `range=7 <mV>` against a `{1.5, 3, 4.5} <mV>` set is a compile error.

For the Pico ADC example, `averaging` is boolean, so after its type is checked there are no additional invalid values. Range and allowed-set validation applies to manifests that actually declare such constraints (for example, a DAC extension). A value not known at compile time is evaluated at the call site and validated by the hook or runtime against the **same declared contract**. A dynamic out-of-set value is a **runtime** failure, surfaced through the response envelope (§5.1.1, §5.2.1) — never a silent success. No grammar change accompanies this rule: the grammar already admits `expression` here; only the former semantic restriction is lifted.

**Rationale.**

1. **One contract, two enforcement points.** The manifest declares the contract once (type, unit, allowed set, default); only the _enforcement point_ moves with what the compiler can prove. This is the `constexpr`/`static_assert` plus runtime-assert split that C++, Rust, and Ada all use for configuration — proven where known, enforced where not.
2. **No artificial gap against the FFI.** A constants-only rule would reject a dynamic `averaging` expression while ordinary FFI calls accept it, forcing dynamic configuration back into plain calls and splitting one concept across two spellings. Parameters stay expressions; `pull` remains the single spelling for a parameterized read, constants or not.
3. **Failures stay loud in both modes.** A constant out-of-set value is a compile error; a dynamic one fails at runtime and is reported in the envelope's `success`/`error_code` (§5.5). In neither mode can a bad parameter silently masquerade as a successful transfer.
4. **Hook signatures stay statically derivable.** The signature _shape_ — parameters in declaration order with their types and units — comes from the manifest, not from the values. Values are ordinary runtime arguments; the ABI derivation (§6) does not depend on constness.

---

## 4. The Manifest Construct

A manifest is a Lale source construct, in the `type`/`end type`, `enum`/`end enum` tradition. Manifest files are Lale code rather than TOML or JSON for one decisive reason: **only Lale syntax can carry `<mV>`**, so the type and unit checker validates the entire bridge to the SDK, not just its spelling.

```lale
// manifest_raspberry_pi_pico.lale
// Raspberry Pi Pico (original first-generation board, RP2040).
//
// This manifest intentionally targets ONLY the non-wireless original Pico.
// It does not target Pico 2, Pico W, Pico WH, or Pico H.
//
// GPIO instance numbering is a Lale-level 1-based ordinal, NOT the GPIO number.
// Mapping:
//   pin  1..23 -> GP0..GP22
//   pin 24..26 -> GP26..GP28
//
// ADC mapping:
//   adc 1 -> ADC0 / GP26 (physical pin 31)
//   adc 2 -> ADC1 / GP27 (physical pin 32)
//   adc 3 -> ADC2 / GP28 (physical pin 34)
//
// GP29 / ADC3 is deliberately omitted: on the original Pico board it is
// connected to the VSYS measurement divider and is not an exposed header GPIO.
// GP23 and GP24 are used for board power-control / VBUS-sense functions.
// GP25 is reserved here for the on-board LED rather than exposed as a general pin.
//
// This file declares channel-to-hook bindings only. The platform/BSP must
// provide the corresponding hook implementations with the ABI-derived
// sensor_reading / actuator_response return types and uptime timestamps.

export manifest raspberry_pi_pico

    // Three externally accessible ADC inputs. RP2040 ADC readings are 12-bit;
    // u16 is used as the payload type because Lale's integer type is wider.
    // averaging=true: average 16 successive conversions (integer mean, rounded down).
    // averaging=false: return one conversion.
    kind adc as u16 in <counts>
        parameter averaging as bool = true
        pull 1 from __pico_adc_gp26
        pull 2 from __pico_adc_gp27
        pull 3 from __pico_adc_gp28
    end kind

    // Digital GPIO available on the 40-pin header.
    // Every instance supports both digital input and digital output.
    kind pin as bool
        pull 1 from __pico_gpio_gp0_read
        push 1 to __pico_gpio_gp0_write
        pull 2 from __pico_gpio_gp1_read
        push 2 to __pico_gpio_gp1_write
        pull 3 from __pico_gpio_gp2_read
        push 3 to __pico_gpio_gp2_write
        pull 4 from __pico_gpio_gp3_read
        push 4 to __pico_gpio_gp3_write
        pull 5 from __pico_gpio_gp4_read
        push 5 to __pico_gpio_gp4_write
        pull 6 from __pico_gpio_gp5_read
        push 6 to __pico_gpio_gp5_write
        pull 7 from __pico_gpio_gp6_read
        push 7 to __pico_gpio_gp6_write
        pull 8 from __pico_gpio_gp7_read
        push 8 to __pico_gpio_gp7_write
        pull 9 from __pico_gpio_gp8_read
        push 9 to __pico_gpio_gp8_write
        pull 10 from __pico_gpio_gp9_read
        push 10 to __pico_gpio_gp9_write
        pull 11 from __pico_gpio_gp10_read
        push 11 to __pico_gpio_gp10_write
        pull 12 from __pico_gpio_gp11_read
        push 12 to __pico_gpio_gp11_write
        pull 13 from __pico_gpio_gp12_read
        push 13 to __pico_gpio_gp12_write
        pull 14 from __pico_gpio_gp13_read
        push 14 to __pico_gpio_gp13_write
        pull 15 from __pico_gpio_gp14_read
        push 15 to __pico_gpio_gp14_write
        pull 16 from __pico_gpio_gp15_read
        push 16 to __pico_gpio_gp15_write
        pull 17 from __pico_gpio_gp16_read
        push 17 to __pico_gpio_gp16_write
        pull 18 from __pico_gpio_gp17_read
        push 18 to __pico_gpio_gp17_write
        pull 19 from __pico_gpio_gp18_read
        push 19 to __pico_gpio_gp18_write
        pull 20 from __pico_gpio_gp19_read
        push 20 to __pico_gpio_gp19_write
        pull 21 from __pico_gpio_gp20_read
        push 21 to __pico_gpio_gp20_write
        pull 22 from __pico_gpio_gp21_read
        push 22 to __pico_gpio_gp21_write
        pull 23 from __pico_gpio_gp22_read
        push 23 to __pico_gpio_gp22_write
        pull 24 from __pico_gpio_gp26_read
        push 24 to __pico_gpio_gp26_write
        pull 25 from __pico_gpio_gp27_read
        push 25 to __pico_gpio_gp27_write
        pull 26 from __pico_gpio_gp28_read
        push 26 to __pico_gpio_gp28_write
    end kind

    // On-board LED, connected to GP25 on the original non-wireless Pico.
    // Output-only: this is an actuator channel, not a general-purpose pin.
    kind led as bool
        push 1 to __pico_led_gp25_write
    end kind
end manifest
```

This is the complete reference manifest, including all 26 digital-pin bindings. It targets **only the original, non-wireless Raspberry Pi Pico (RP2040)** — not Pico 2, Pico W, Pico WH, or Pico H. The examples in §7 use this manifest unless explicitly labelled as extensions requiring additional hardware.

**ADC parameter semantics.** The `averaging` parameter is a meaningful software-level ADC option: `true` asks the hook to average 16 successive conversions (integer mean, rounded down); `false` asks it to return a single conversion. It is a boolean, so both values are valid and there is no unresolved numeric range constraint. The ADC payload remains a raw 12-bit conversion count represented as `u16 in <counts>`; averaging does not turn it into a calibrated voltage.

**Pico hardware constraints.** The original Pico exposes three ADC inputs on GP26–GP28. GP29/ADC3 is used internally for VSYS measurement; GP23 and GP24 have board power-control/VBUS-sense roles; GP25 is the on-board LED. GP26–GP28 are shared between ADC and digital GPIO modes, so applications must not assume that the same physical pin can serve both functions simultaneously without appropriate configuration. The RP2040 has no native DAC, and the standard Pico has no on-board barometer. Those remain valid examples of channels on other boards, not channels in this reference manifest.

**Symmetry of the bindings.** `pull 1 from hook` says _reading instance 1 comes from here_; `push 1 to hook` says _writes to instance 1 go there_. The user-facing syntax and the manifest use the same two verbs, the same two particles, in mirrored directions — one concept to learn. The call site matches: `pull from adc 1` and `push true to pin 1`.

**Kinds declare the payload's type; the envelope is uniform.** The kind's `as u16 in <counts>` clause declares the type and unit of the _reading inside the envelope_ — the `value` field's payload when the transfer succeeds. The kind's type appears in the manifest exactly where it is checked by the unit system; the envelope wrapper (§5.1.1) is identical for every kind and every channel. So `var r = pull from adc 1` always yields a `sensor_reading`, and `r.value` is `some(raw_value::u16(…))` when the ADC succeeds — while `pull from adc 1 + 5 <mV>` fails type checking because `sensor_reading` is not a numeric type.

**Per-instance symbols.** Each bound instance names exactly one platform symbol; there is no dispatch table in v1. This matches LDP-0002's one-hook pattern and suits embedded code-size budgets. A generic `__dispatch(kind, id, …)` entry point is a possible ABI alternative later (O7).

**Scoping and imports (open: O3).** The working model: a manifest is a module; an application brings channels into scope with the existing `use` system —

```lale
use all from local.manifest_raspberry_pi_pico
```

— and two manifests contributing the same kind name is a compile error, not a silent override. Whether a program may combine manifests (e.g. CPU board + sensor shield) is open point O3
---

## 5. Semantics

### 5.1 `pull`

`pull` is an **expression** producing a **`sensor_reading`** (§5.1.1): the transfer's completion metadata plus the reading itself, wrapped in a uniform envelope. Each evaluation performs **one fresh read** of the channel: the compiler must not eliminate, cache, merge, or reorder reads (the impurity rule of LDP-0002 §4.5, generalized to all channels). Two `pull` reads of the same source in one expression may legitimately differ — their `.value` fields can differ — and the no-merging rule is what makes the difference observable.

Like `__lale_read_uptime()`, the reading may be quantized to the platform's resolution; repetition is normal, not an error.

Because the return is an envelope, the reader must unwrap before using the reading: `pull from adc 1 + 5 <mV>` fails type checking (an envelope is not a numeric value), and the idiom is `var r = pull from adc 1; when r.success and r.validity == some(true) … r.value …`. **Ergonomic access to `r.value` is open point O16** — the pattern-matching form, a postfix unwrap, and a checked-pull variant are all candidates; examples in §7 use an illustrative `unwrap_*` helper to sidestep the still-open syntax.

#### 5.1.1 `sensor_reading` — pull's return value

| Field        | Type          | Optionality | Meaning                                                                                                        |
| ------------ | ------------- | ----------- | -------------------------------------------------------------------------------------------------------------- |
| `uptime`     | `u64 in <ns>` | mandatory   | Completion time of the transfer (boot-time clock value, filled by the hook via `__lale_read_uptime()`)         |
| `success`    | `bool`        | mandatory   | Did the transfer succeed                                                                                       |
| `error_code` | `i32`         | optional    | Diagnostic code when `success == false`; unused otherwise                                                      |
| `validity`   | `bool`        | optional    | A _successful_ read may still be _invalid_ (e.g. board sections powered down)                                  |
| `value`      | `raw_value`   | optional    | The reading, wrapped in the `raw_value` payload enum (O10); present only when `success` and validity both hold |

`uptime` and `success` are mandatory because **a failed read must never look like a valid one**, and because timestamping every reading is what makes uniform logging trivial. The `uptime` **field** is the value of the platform's boot-time counter at the instant the transfer completed — the same quantity LDP-0002's `__lale_read_uptime()` returns. The hook fills it by calling `__lale_read_uptime()`; the field is not a channel and does not expose `uptime` as a kind (see §1's scope paragraph). `error_code` is optional for the same reason as in the push response (§5.2.1): it is diagnostic, not a control-flow input. `validity` and `value` are **pull-only** — a write produces no value and has no invalidity concept distinct from failure — which is what makes `sensor_reading` _similar but different_ to `actuator_response`: the shared three fields are the completion metadata; the two extra fields are the reading. **Whether `value` stays enum-wrapped or is typed per kind is O10's remaining decision** (interacts with O12).

### 5.2 `push`

`push` is an **expression** producing an **`actuator_response`** (§5.2.1): the transfer's completion time, its success, and — when applicable — an error code. The response mirrors pull's reading envelope (§5.1.1) in its mandatory metadata, but carries no payload — a write produces no value. The value expression and the parameter expressions are fully evaluated first, then the transfer happens, then the next statement runs (§5.3).

Because `push` is an expression, its response may be **discarded without a warning**: `push true to pin 1` on its own line is a valid expression statement whose value is simply unused, exactly as any unused expression value is. The fire-and-forget idiom remains the common case; the response is there when a command log needs it:

```lale
push true to pin 1                        // fire-and-forget: response discarded
var r = push true to pin 1                // capture the completion metadata
when r.success
    log_command("pin1 high", r.uptime)
end when
```

Direction uses `to` so the line reads as English and cannot be confused with assignment, which targets variables. Errors are loud and compile-time where provable: pushing to a kind that declares no `push` bindings gives _"channel kind 'adc' is pull-only — it declares no push bindings"_; pushing `1` to a `pin as bool` fails the type checker; a dynamic parameter value out of its declared set fails at runtime and is reported in the response's `success`/`error_code` (§5.5). **A failed write never looks like a successful one**, because the mandatory `success` flag is `false`.

When channel operations appear in the same expression, they execute in source order — left to right — and each completes before the next begins, consistent with the blocking contract (§5.3). Short-circuit semantics of `and`/`or` presumably also suppress a right-operand channel operation when the left short-circuits; the exact normative statement is O15.

#### 5.2.1 `actuator_response` — push's return value

| Field        | Type          | Optionality | Meaning                                                                                                |
| ------------ | ------------- | ----------- | ------------------------------------------------------------------------------------------------------ |
| `uptime`     | `u64 in <ns>` | mandatory   | Completion time of the transfer (boot-time clock value, filled by the hook via `__lale_read_uptime()`) |
| `success`    | `bool`        | mandatory   | Did the transfer succeed                                                                               |
| `error_code` | `i32`         | optional    | Diagnostic code when `success == false`; unused otherwise                                              |

`uptime` and `success` are mandatory because **a silently failed write is worse than a silently failed read**: the program would otherwise proceed as if it had actuated something. As with `sensor_reading.uptime`, the field is filled by the hook from `__lale_read_uptime()` and is not a channel. `error_code` is optional for the same reason as in the pull envelope (§5.1.1). `sensor_reading` and `actuator_response` are **similar but different** — both carry the three shared fields, only `sensor_reading` carries `validity` and `value`. **(Whether the types share a common base or are structurally distinct is O10. Whether a response failure is also _automatically_ injected into the error stack is O14; the leaning is no — a discarded response is an intentional choice.)**

### 5.3 Blocking

**Every `pull` and `push` completes its transfer before the next statement executes.** This is a _decided, normative contract_ — not a placeholder for a future async model.

Consequences:

- A hook may use interrupts or DMA internally but must not return before the transfer is complete.
- There are no timeouts, cancellation, or queueing in the core language.
- On a board equipped with an I²C barometer, `pull from barometer` may block for milliseconds. That is the contract, not a bug; the barometer is an extension, not part of the Pico reference manifest.
- Asynchronous and multi-threaded operation, when introduced in later versions per the roadmap, will arrive with its **own explicit mechanisms** — offloading a blocking transfer into a task, or additional async channel APIs — layered _above_ these primitives. They will not appear as a quiet weakening of this rule.

**Rationale.** Making `pull` sometimes-non-blocking in v1 would bake a half-async model into the grammar: every call site would have to reason about cancellation, queueing, and partial results before the language has the concurrency concepts to express those concerns honestly. A synchronous primitive with a visible cost is the smaller, more composable commitment — concurrency mechanisms later can wrap or offload blocking transfers without redefining them.

### 5.4 Coherent snapshots

The **platform** (SDK or BSP) — not the compiler — must deliver a coherent read: a sample whose parts belong to the same instant, no torn multi-register values, no wrap between reads (the generalization of LDP-0002 §4.3). For GPIO this is trivial; for a muxed ADC bank it is the same discipline the uptime contract already states. The `sensor_reading.uptime` field records the instant the sample belongs to.

### 5.5 Failure handling

Pull and push hooks report conditions through the response envelope — `success == false` with an optional `error_code` — and **runtime parameter-validation failures (§3.4) surface through the same channel**, reported exactly like any other failed transfer. A hook must never return a sentinel value indistinguishable from a real reading, nor — for push — a silent success on a failed write; the mandatory `success` flag is what makes this invariant enforceable, in both directions. **Whether a failure is additionally auto-injected into Lale's error stack is O14; the leaning is no** — a discarded response is an intentional choice, and auto-injection would couple transfer failures to a specific logging mechanism with side effects. The same reasoning as LDP-0002 §5's rejection of a silent zero on clock failure still applies, at a stronger level: not only does a failed read not look like a good reading, a _successful_ read now also carries the timestamp at which it was taken.

---

## 6. Lowering and ABI

The compiler lowers each channel access to an **ordinary call** of the bound platform symbol; parameter expressions are evaluated in declaration order at the call site and passed as runtime arguments. Pull hooks return `sensor_reading`; push hooks return `actuator_response`:

- `pull from adc 1, averaging=true` → evaluate `true`, then `call __pico_adc_gp26(true)` → `sensor_reading`
- `pull from adc 1, averaging=averaging_enabled` → evaluate `averaging_enabled`, then `call __pico_adc_gp26(averaging_enabled)` → `sensor_reading`
- `push true to pin 1` → `call __pico_gpio_gp0_write(true)` (returns `actuator_response`)
- `var r = push true to pin 1` → `var r = call __pico_gpio_gp0_write(true)`

**Implied hook signatures.** The compiler derives each hook's signature mechanically: the kind's parameters, in declaration order, as arguments, plus for `push` the written value as an additional first argument; `pull` returns `sensor_reading`; `push` returns `actuator_response`. For the Pico reference manifest:

```text
__pico_adc_gp26(averaging as bool) returns sensor_reading
__pico_gpio_gp0_read() returns sensor_reading
__pico_gpio_gp0_write(value as bool) returns actuator_response
```

**Hooks fill the envelope's `.uptime`.** Every hook must populate the mandatory `uptime` field of the envelope it returns by calling `__lale_read_uptime()` at the moment the transfer completes. This is a small additional obligation on each hook, and it uses the LDP-0002 raw hook exactly as it exists today — the platform already must supply that hook, so no new per-target primitive is required. A hook that does not fill `.uptime` violates the envelope contract; conformance testing (below) treats it like any other hook-contract violation. Whether the compiler synthesizes a small wrapper to guarantee this, or trusts the hook to do it, is an implementation detail; the ABI contract is that the returned envelope has `.uptime` populated from the platform's boot-time clock.

**Effect marking.** Every lowered call inherits the `import fn` effectful treatment of LDP-0002 §5: no folding, no common-subexpression elimination, no reordering. The optimizer sees a plain call, so the §9-style optimizer test extends by adding channel cases rather than new machinery. With `push` now an expression, its effectful treatment is identical: the compiler must not drop, merge, or reorder it even when the response is discarded.

**Conformance.** A manifest declares what the board provides; `doc/ABI_SPECIFICATION.md` records, per target, resolution, blocking duration class, and any declared reductions — the two-level conformance philosophy of LDP-0002 §5 carried over: degradation is declared, never silent.

---

## 7. Examples

Unless stated otherwise, the examples in this section target the original Raspberry Pi Pico and use the manifest declared in §4 (imported as `local.manifest_raspberry_pi_pico`). The `adc`, `pin`, and `led` channels referenced below are all declared by that manifest.

### 7.1 Reading sensors with parameters

```lale
use all from local.manifest_raspberry_pi_pico

// Average 16 successive ADC conversions (the manifest default is true).
var adc_r = pull from adc 1, averaging=true
when adc_r.success and adc_r.validity == some(true)
    var raw as u16 in <counts> = unwrap_u16(adc_r.value)   // unwrap is illustrative; see O16
    process_adc(raw)
end when

// A digital input on GP0.
var pin_r = pull from pin 1
```

### 7.2 Deadline loop (was LDP-0002 §6.2)

Until the separate platform-introspection proposal lands, the boot-time counter is reached through LDP-0002's raw hook. The loop reads exactly as it does today:

```lale
var started as u64 in <ns> = __lale_read_uptime()

loop
    when __lale_read_uptime() >= started + 1000000000 <ns>  // 1 s elapsed
        exit loop
    end when
    do_step()
end loop
```

### 7.3 Debounce: two reads may differ

```lale
// Two consecutive reads, never merged by the optimizer — even when the readings
// happen to be equal. Comparing their .value fields is the debounce idiom.
var a = pull from pin 1
var b = pull from pin 1
when a.success and b.success
    when a.value != b.value
        // contact bounce: a and b came from two distinct transfers
        button_bouncing()
    end when
end when
```

### 7.4 Actuation

```lale
push true to pin 1                        // drive GP0 high; response discarded
push true to led                        // turn the on-board GP25 LED on

// When the completion metadata matters:
var r = push true to led
when r.success
    log_command("on-board LED on", r.uptime)
end when
```

### 7.5 Type checking at the hardware boundary

```lale
// Valid: envelope fields used with the right types.
var last_r = pull from adc 1
var raw_r = pull from adc 1
when last_r.success and raw_r.success
    // `last_r.value` and `raw_r.value` are raw_value enums; unwrap before comparing
    // (illustrative unwrap — see O16)
    when unwrap_u16(raw_r.value) > unwrap_u16(last_r.value)
        rising_edge()
    end when
end when

// Invalid: envelope + unit (caught by the type checker)
// var x = pull from adc 1 + 5 <mV>        // compile error: sensor_reading + a unit-typed value

// Invalid: wrong parameter type/unit (caught by the type checker)
// var bad = pull from adc 1, averaging=3 <mV> // compile error: bool expected

// Invalid: wrong actuator payload type (caught by the type checker)
// push 1 to pin 1                         // compile error: bool expected
```

### 7.6 Constant vs. dynamic parameter values

```lale
// Constant: validated entirely at compile time.
var a_r = pull from adc 1, averaging=false

// Dynamic: type checked at compile time, value evaluated at runtime.
var averaging_enabled as bool = compute_averaging_setting()
var b_r = pull from adc 1, averaging=averaging_enabled
```

### 7.7 Command log via the push response

```lale
var r = push true to led
when r.success
    log_command("on-board LED on", r.uptime)
end when
when not r.success
    // r.error_code carries the diagnostic; never a silent success on a failed write
    log_failure("on-board LED", r.uptime, r.error_code)
end when
```

### 7.8 Full envelope handling for an ADC input

```lale
var r = pull from adc 1, averaging=true
when not r.success
    // transfer failed; r.error_code explains
    log_failure("adc1", r.uptime, r.error_code)
end when
when r.success and r.validity == some(false)
    // successful transfer, but data is invalid (e.g. the input is unavailable)
    log_degraded("adc1", r.uptime)
end when
when r.success and r.validity == some(true)
    // a valid raw ADC count
    when r.value is some(raw_value::u16 as counts)
        process_adc(counts)
    end when
end when
```

### 7.9 Extensions requiring additional hardware (not part of the Pico manifest)

The following examples illustrate that the same channel model also covers devices a board vendor may expose through another manifest. They are **not** valid against `manifest_raspberry_pi_pico`: the original Pico has no native DAC and no on-board barometer.

```lale
// On a board whose manifest declares a barometer channel:
var pressure_r = pull from barometer

// On a board whose manifest declares a DAC channel and its range parameter:
push 2.5 <V> to dac 1, range=3 <V>

// A DAC command response can be captured in exactly the same way:
var dac_r = push 2.5 <V> to dac 1, range=3 <V>
when dac_r.success
    log_command("dac1 set", dac_r.uptime)
end when
```

For example, an extension board could declare the additional channels as follows:

```lale
kind barometer as f64 in <Pa>
    pull 1 from __board_baro_read
end kind

kind dac as f64 in <V>
    parameter range as f64 in <V> = 3 <V>
    push 1 to __board_dac0_write
end kind
```

These declarations are illustrative only; the extension manifest must match the actual sensor and DAC hardware and their hook implementations. They are not implicit or universal channels
---

## 8. Relation to Other Concepts

- **`__lale_read_uptime()` (LDP-0002).** Unchanged as an ABI hook: it still returns `u64 in <ns>`. LDP-0008 does **not** add a user-facing spelling for it — `uptime` is not a channel kind (§1, §2) and `pull from uptime` does not parse. LDP-0008 does **not** consume any keyword on uptime's behalf. The raw hook remains the only way to read the boot-time clock until the separate platform-introspection proposal (see §1) provides a nicer spelling. Hooks _use_ `__lale_read_uptime()` to fill the `.uptime` field on the envelopes they return (§6); that is an ABI implementation detail, not a user-facing facility. The semantic rules LDP-0008 generalizes from LDP-0002 (§4.5 impurity, §4.3 coherent snapshots, §5 conformance) apply to device channels; the boot-time clock itself remains governed by LDP-0002 unchanged. LDP-0002's §8 rejected rows ("keyword `uptime`", "bare `uptime()` without the `__lale_` prefix") remain rejected; whether a future proposal introduces a better spelling for the raw hook is that proposal's question.
- **Platform introspection (future proposal).** The boot-time counter, CPU clock frequency, and CPU die temperature are properties of the platform, not devices, and are out of scope for this proposal. Their declaration mechanism, conformance levels, and access spelling belong to a separate proposal — likely using LDP-0005's `lexicon` container as its data model. LDP-0008 does not constrain that proposal except by occupying the keyword pair `pull`/`push` for device transfers; the future proposal will pick its own vocabulary.
- **Function calls and FFI.** Channels are not functions. Configuration that mutates device state at runtime (gain changes initiated by logic, sensor modes with side effects) remains a normal function through the existing C FFI; `pull`/`push` are transfers only. Note the symmetry preserved by §3.4: a dynamic parameter expression (such as the Pico ADC's `averaging=` setting) means channels accept runtime values just as FFI calls do, so users never have to leave the channel spelling merely because a value is not constant.
- **`allocate`/`release`.** Orthogonal: channels transfer values; memory management manages memory. No interaction beyond both being effectful.
- **The error stack.** Integration of hook failures with `add error`/`alert error messages` is open point O5; runtime parameter validation failures ride the response envelope (§5.5). Whether a failed transfer is _additionally_ auto-injected into the error stack is O14; the leaning is no.
- **Push's response and pull's envelope.** The two directions of every transfer get symmetric response types — `sensor_reading` (pull, §5.1.1) and `actuator_response` (push, §5.2.1). Both carry the mandatory completion metadata (`uptime`, `success`) and an optional diagnostic code; they differ in the pull-only reading (`validity`, `value`). A push response may be discarded warning-free (the fire-and-forget idiom); a pull envelope's `value` is used when the reader wants the reading, and its `.uptime` is the completion timestamp the logger can record.
- **Concurrency (roadmap).** The blocking contract (§5.3) is decided and designed to survive the arrival of async/threading: those features will add explicit mechanisms above these primitives rather than weakening them.
- **`read`/`write`.** Stdin/stdout keep their existing statement keywords. Channel I/O gets its own vocabulary (`pull`/`push`) because it is expression-position, parameterized, unit-checked, and returns a completion envelope — different enough to deserve different words.

---

## 9. Alternatives Considered

> **Note on the uptime-flavoured rows below.** Several alternatives below were originally considered in this proposal's context because `uptime` was, at earlier revisions, proposed as the first "universal channel kind". Revision 8 removes `uptime` from this proposal's scope (see §1); those rows are retained here for the historical record and are **relevant to the future platform-introspection proposal**, which will make its own decisions about how to expose the boot-time clock. They are not decisions LDP-0008 is making.

| Alternative                                                                                           | Rejected because                                                                                                                                                                                                                                                                                                                                    |
| ----------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Bare `uptime` via nullary-call elision** (reference `uptime` without parentheses, meaning the call) | A bare identifier cannot show a reader whether it is a computation or a hardware read; also poses a future collision with first-class function values. _Relevant to the future platform-introspection proposal._                                                                                                                                    |
| **Friendly stdlib wrapper `uptime()` only**                                                           | Still an opaque call; no I/O visibility; nothing generalizes to `pin1`; no story for boards. _Relevant to the future platform-introspection proposal._                                                                                                                                                                                              |
| **`#uptime` in the `comp_const` family**                                                              | The `#` family is compile-time-constant; a runtime, effectful read would be its first live-evaluated member, and `var up = #uptime` reads as compiler jargon. _Relevant to the future platform-introspection proposal._                                                                                                                             |
| **`clock.uptime` / `system.uptime` property style**                                                   | Effectfully proposal 1 behind a module path; bare names remain ambiguous at the dot; does not extend naturally to parameterized devices. _Relevant to the future platform-introspection proposal._                                                                                                                                                  |
| **C-style MMIO through `pointer`/`unsafe value at`**                                                  | Pushes board knowledge into every application; no name resolution, no unit checking, no loud errors for unknown channels.                                                                                                                                                                                                                           |
| **`pull`/`push` as functions in the standard library**                                                | Loses the namespace isolation (channel names would collide with variables); loses the grammar's clean `adc 1, range=3 <mV>` parameter form.                                                                                                                                                                                                         |
| **Reserving `pull`/`push`/`manifest` as true keywords**                                               | Contradicts Lale's no-reserved-words design; the positional guards achieve reservation-free parsing (§3.2).                                                                                                                                                                                                                                         |
| **Stringly-typed channel queries (`pull("adc", 1, …)`)**                                              | Defers all checking to runtime; named kinds with manifest checking catch errors at compile time (§1, §4).                                                                                                                                                                                                                                           |
| **Runtime-dispatched hooks (`__dispatch(kind, id, …)`)**                                              | Deferred (O7): per-instance symbols match LDP-0002's one-hook pattern and embedded code-size budgets; revisit only if code size demands it.                                                                                                                                                                                                         |
| **Constants-only parameters** (reject non-constant expressions)                                       | Rejects `range=gain_var` while ordinary FFI calls accept it, forcing dynamic configuration into plain calls and splitting one concept across two spellings; the compiler can check constants and leave the rest to a runtime check against the same declared contract (§3.4).                                                                       |
| **Async/non-blocking `pull` in v1**                                                                   | Would bake a half-async model into the grammar before the language has concurrency mechanisms; a synchronous primitive with a visible cost lets later async/threading layer above rather than redefine it (§5.3).                                                                                                                                   |
| **`push` as a statement** (no return value by design)                                                 | Discards completion metadata the platform already has for free; asymmetric with `pull`; leaves runtime push failures (I²C NAK, invalid dynamic parameter) with no reporting surface; breaks command-log idiom. `push` as an expression with warning-free discard preserves the fire-and-forget spelling (§5.2, O1, O9).                             |
| **One unified response type for pull and push**                                                       | Pull carries a payload (`value`) plus a `validity` flag; push produces no value and has no invalidity concept. A single type would either force a fake payload field or a structurally-unused variant on push. Two similar-but-different types are honest (§5.1.1, §5.2.1, O10).                                                                    |
| **`pull` returning a raw value** (no `sensor_reading` envelope)                                       | Hides the completion timestamp and success flag the platform already knows; gives runtime parameter-validation failures no reporting surface; makes a failed read indistinguishable from a valid one (the very sentinel problem §5.5 rejects). The envelope is mandatory for every `pull` (§5.1).                                                   |
| **`fetch`/`push` as the verb pair** (Revision 6's proposal)                                           | Not an English antonym pair; the call site is asymmetric (`fetch adc 1` with no particle vs. `push … to`); `pull`/`push` gives matching `from`/`to` particles at both call site and manifest, and the pair is a stable English antonym. Surveyed in O13.                                                                                            |
| **`get`/`set` as the verb pair**                                                                      | `set` inverts the value-first grammar (`set true to pin 1` reads backwards; English is "set pin 1 to true") and fails the manifest position (`set 1 to hook` reads as assignment); both are prime vocabulary the language will want for property access and collection indexing; `read`/`write` are already taken by stdin/stdout. Surveyed in O13. |
| **`sample`/`drive`, `sense`/`drive`, `capture`/`send`** (other survey pairs)                          | `drive` fails the manifest particle position ("drive 1 to hook" is odd); `send` is communication-flavored; none of the pairs match the whole-position English antonym quality of `pull`/`push`. Surveyed in O13.                                                                                                                                    |

---

## 10. Consequences

- **Four positional, non-reserved words enter the grammar** (`pull`, `push`, `manifest`, and the binding particles `to`/`from`), plus `kind`/`parameter` inside manifest bodies. All are guarded by `!identifier_continue`, so no variable named `pull`, `push`, `kind`, or `manifest` breaks. The grammar grows three expression rules (`pull_expr`, `push_expr`, `channel_ref`) and two declaration rules; no existing rule changes meaning.
- **I/O becomes visible in source text.** Every hardware access carries `pull` or `push`, extending the honesty-marker convention (`unsafe`, `ref`, `copy`).
- **The two transfer directions are syntactically symmetric.** `pull from <source>` mirrors `push <value> to <destination>` at the call site, and `pull 1 from hook` mirrors `push 1 to hook` in the manifest. A reader learns one concept — direction plus particle — and applies it everywhere.
- **Channel names cannot collide with variables.** The pull/push-position namespace is resolved against manifests, not scopes; shadowing is impossible by construction, retiring the shadowing question that arose for bare-name elision.
- **Board specificity moves entirely into manifests.** The compiler learns the channel concept once; vendors and projects own the mapping. Cross-board portability failures are compile errors listing the known channels — loud, never silent.
- **Parameter checking is layered.** Compile time owns types, units, parameter presence, and the values of compile-time constants (against declared defaults, allowed sets, and ranges). Runtime owns dynamic values, validated against the same declared contract and reported through the response envelope — never as a sentinel. The ABI's signature derivation depends only on the declared parameter list, so dynamic values cost nothing at the ABI level.
- **Both transfer directions return an envelope.** `pull` yields `sensor_reading` (mandatory `uptime` and `success`, optional `error_code`, optional `validity`, optional `value`); `push` yields `actuator_response` (mandatory `uptime` and `success`, optional `error_code`) and may be discarded without warning, preserving fire-and-forget. Every transfer is timestamped and every failure is observable; a failed transfer can never look like a successful one. The ABI cost is real — hooks now construct an envelope rather than return a bare value, and must fill `.uptime` from `__lale_read_uptime()` — but uniform completion metadata is what makes command logging and error reporting work in both directions.
- **The blocking contract is decided and normative.** Slow devices slow the program; that is documented, visible behavior. Async and threading, when they arrive, layer explicit mechanisms above `pull`/`push` rather than weakening them — a blocking transfer can be offloaded into a task, but a channel access is never quietly non-blocking.
- **LDP-0002 is untouched.** `__lale_read_uptime()` remains exactly as it is — the raw hook for the boot-time counter. Hooks call it to fill the envelope's `.uptime`; users call it directly when they need the raw value. No `uptime` channel kind is introduced; `pull from uptime` does not parse. LDP-0002's §2–§5 contract is unchanged.
- **Platform-introspection values are out of scope.** `uptime`, clock frequency, and temperature are not channels in this proposal. Their story — declaration, conformance, and spelling — belongs to a separate proposal (see §1). LDP-0008 does not constrain that proposal beyond occupying the `pull`/`push` keywords for device transfers.
- **Reading ergonomics is the notable new cost.** Because `pull` yields an envelope, the common idiom `var raw as u16 in <counts> = pull from adc 1` becomes `var r = pull from adc 1; when r.success and r.validity == some(true) … unwrap(r.value) …`. The unwrapping form is O16; some ergonomic mechanism (pattern matching, postfix unwrap, or a checked-pull variant) is likely needed so that simple device reads remain simple. The strongest motivating case for a cheap unwrap — reading `uptime` — is no longer in scope, but the cost is real for device reads.
- **A new artifact type enters repositories**: manifest files, written in Lale, exported, and imported through the existing module system. Tooling (docs, unused-symbol detection) should learn that `kind` and `parameter` names are public API surface.
- **Interpreter and AOT must agree** (the LDP-0002 Darwin lesson): both resolve channels through the same manifest semantics, the same implied hook signatures, and the same split of compile-time vs. runtime parameter validation.

---

## 11. Acceptance Criteria for 1.0.0 (to be scheduled; O6)

| Requirement                                                                                                                                                                                  | Verification                |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------- |
| `pull from <kind>` and `pull from <kind> <id>` parse and resolve against a manifest, yielding `sensor_reading`                                                                               | parse + type-checker test   |
| `pull <kind> …` without the `from` particle is a parse error (the particle is mandatory)                                                                                                     | parse test                  |
| `pull from uptime` is a **compile error** — `uptime` is not a channel kind (§1's scope, §2)                                                                                                  | diagnostics test            |
| `sensor_reading` fields are typed and optional as in §5.1.1: `uptime`/`success` mandatory; `error_code`/`validity`/`value` optional                                                          | type-checker test           |
| `actuator_response` fields are typed and optional as in §5.2.1: `uptime`/`success` mandatory; `error_code` optional                                                                          | type-checker test           |
| The `.uptime` field on both envelope types is populated at runtime with the value of `__lale_read_uptime()` at completion                                                                    | platform test               |
| `sensor_reading.value` is absent when `success == false`                                                                                                                                     | type-checker + runtime test |
| Instance id may be omitted iff the kind declares exactly one instance                                                                                                                        | type-checker test           |
| `pull from adc id=1` and `pull from adc 1` are equivalent                                                                                                                                    | equivalence test            |
| Named parameters type- and unit-check against manifest declarations; unknown names are compile errors                                                                                        | type-checker test           |
| Constant parameter values are validated against declared defaults, allowed sets, and ranges at compile time                                                                                  | type-checker test           |
| Non-constant parameter expressions are accepted, evaluated at the call site, and validated at runtime                                                                                        | type-checker + runtime test |
| A dynamic out-of-set parameter value fails at runtime through the response envelope, never as a sentinel reading                                                                             | platform test               |
| A parameter without a manifest default is required at every call site                                                                                                                        | type-checker test           |
| Unknown kind or instance is a compile error listing known channels                                                                                                                           | diagnostics test            |
| `push <expr> to <channel>` parses as an expression returning `actuator_response`                                                                                                             | parse + type-checker test   |
| `push` to a pull-only kind is a compile error                                                                                                                                                | type-checker test           |
| Bare `push ...` on its own line discards the response without a warning                                                                                                                      | parse + warning test        |
| `var r = push ...` binds the response; `r.success`, `r.uptime`, `r.error_code` are accessible and typed correctly                                                                            | type-checker test           |
| A failed push reports `success == false` in the response; the response is captured even on failure                                                                                           | platform test               |
| Two pushes (or pulls) in one expression execute left-to-right, each completing before the next begins                                                                                        | platform test               |
| `var pull = 3`, `var push = 5`, `var kind = 3`, `var manifest = 1` all remain valid definitions                                                                                              | grammar test                |
| Two `pull` reads in one expression are never merged or reordered; pushes are never eliminated or reordered                                                                                   | optimizer test              |
| Channels resolve and compile without the standard library (embedded builtins still supply only what manifests declare; no builtin `uptime` kind)                                             | build test                  |
| Implied hook signatures match the ABI specification's derivation rule — pull hooks return `sensor_reading`, push hooks return `actuator_response` — for both constant and dynamic call sites | ABI test                    |
| Each hook transfer completes before the next statement executes (blocking contract)                                                                                                          | platform test               |
| Pull/push type- and unit-check end to end on a reference board manifest                                                                                                                      | integration test            |

---

## 12. Open Points

| #   | Open point                                                            | State                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| --- | --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| O1  | Push syntax and grammatical form                                      | **Resolved (Revision 5)**: `push` is an expression of the same syntactic shape as `pull` — `push <expr> to <channel> [parameters]` — returning an `actuator_response` (O9). Bare `push ...` on its own line is an ordinary expression statement whose response is discarded, warning-free.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| O2  | Parameter constness                                                   | **Resolved-in-direction (Revision 4)**: mixed model adopted. Parameters are arbitrary expressions; the compiler checks types, units, and parameter presence, and validates the values of compile-time constants against declared defaults, allowed sets, and ranges; dynamic values are validated at runtime. Remaining: where runtime validation lives (hook vs. shared runtime helper), whether parameter-validation failure is distinguishable from transfer failure in the response, and the hook ABI for that status.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| O3  | Manifest scoping, composition, and namespaces                         | Open — **revised**: working model extended to multi-controller systems. A manifest (board, shield, or separate microcontroller) may be given a **namespace**, and channel accesses may address a specific controller through it, e.g. `myBoard:push dac 1 3 <mV>` or `shield:pull from barometer`. Same-kind contributions from different namespaces coexist instead of colliding. Undecided: namespace syntax (colon, dot, keyword), whether unqualified access stays valid when exactly one manifest is in scope, whether namespaces map 1:1 to manifests, and how namespace-qualified hooks are routed at the ABI level.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| O4  | Parameter constraints in manifests                                    | Open. The manifest's parameter contract currently includes type, unit, and optional default. It may also need an allowed set and/or numeric range, so the compiler can reject invalid constants and the runtime can validate dynamic values. The exact syntax and interaction between default, allowed set, and range remain to be decided.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| O5  | Error-stack integration                                               | Open. Should channel failures be integrated with Lale's existing `add error` / `alert error messages` mechanism, or should the response envelope remain the sole reporting mechanism? This interacts with O14.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| O6  | 1.0.0 milestone and scheduling                                        | Open. Acceptance criteria are listed in §11; implementation scheduling and milestone assignment remain to be decided.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| O7  | Hook dispatch strategy                                                | Open. V1 uses one per-instance hook symbol, as in LDP-0002. A generic dispatch hook such as `__dispatch(kind, id, …)` could reduce manifest symbol count but adds runtime dispatch and may be less suitable for embedded targets. Revisit only if code size or target integration demonstrates a need.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| O8  | Manifest validation and diagnostics                                   | Open. Define validation for duplicate kinds, duplicate instance ids, duplicate bindings, conflicting pull/push declarations, unresolved hook symbols, and malformed parameter declarations. Diagnostics should identify the manifest and declaration involved.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| O9  | Standardized push response                                            | **Resolved (Revision 5)**: `push` returns `actuator_response` with mandatory `uptime` and `success`, optional `error_code`; response may be discarded warning-free.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| O10 | Standard reading envelope for pull, incl. draft types                 | **Resolved-in-shape (Revision 6)**: `pull` **always** returns a `sensor_reading` envelope — mandatory for every pull, no opt-in, no raw-value escape. Fields per §5.1.1: `uptime` and `success` mandatory; `error_code`, `validity`, and `value` optional, with `validity` and `value` pull-only (which is what makes `sensor_reading` _similar but different_ to `actuator_response`). The envelope is also the reporting surface for runtime parameter-validation failures (O2). Remaining questions: whether `value` stays enum-wrapped (`raw_value`) or is typed per kind (interacts with O12); whether the two envelope types share a common base or are structurally distinct; the `error_code` vocabulary; the exact hook construction pattern for `sensor_reading` (including how `.uptime` is filled, per §6 — the ABI contract is that the hook fills it from `__lale_read_uptime()`).                                                                                                                                                                                                                                               |
| O11 | ~~Additional universal channels beyond uptime~~                       | **Moved to a separate proposal (Revision 8)**. The question of additional _universal_ channels — die/board temperature, clock frequency, and similar platform-introspection values — is no longer part of LDP-0008. Those values are properties of the platform, not devices, and belong to the future platform-introspection proposal mentioned in §1. LDP-0008 does not decide their declaration, conformance levels, or spelling. The O-number is retained here so later documents can reference it; do not re-use.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| O12 | Raw values vs. engineering values at the channel boundary             | Open — **new**. The raw-values-only doctrine (§4, "honest raw types") needs serious reconsideration. On the push side especially, engineering values are more intuitive: `push 3 <mV> to dac 1` (or `2.5 <V>`) reads far better than pushing raw counts; on the pull side, a barometer declaring `<Pa>` already implies calibration somewhere. Working optionality split: **raw value mandatory, engineering value optional** (complements the O10 envelope, where both could coexist as separate fields). To decide: may kinds declare engineering units; where conversion lives (SDK hook, manifest-declared scale/offset, library function, or combination); how conversion interacts with the envelope's `value` field (O10) and whether raw readings remain retrievable.                                                                                                                                                                                                                                                                                                                                                                  |
| O13 | Keyword naming review for `pull`/`push`                               | **Resolved (Revision 7)**: `pull`/`push` chosen. Survey outcome: **read side** — `pull` (chosen), `read` (taken by stdin), `sample`, `sense`, `acquire`, `capture`, `fetch`, `get`, `measure`, `probe`, `poll` (misleading — semantics are blocking), `retrieve`/`query` (heavy/ambiguous). **Write side** — `push` (chosen), `write` (taken by stdout), `drive` (fails manifest position: "drive 1 to hook"), `set` (inverts value-first grammar and reads as assignment in the manifest), `emit` (signal-flavored, fails manifest position), `send` (communication-flavored), `output` (awkward as verb), `apply`, `actuate` (narrow). **Pair decision** — `pull`/`push` is a stable English antonym pair and produces matched `from`/`to` particles at both call site and manifest, with no vocabulary cost against future property/collection keywords. `get`/`set` loses on the manifest position and vocabulary cost; `fetch`/`push` loses on the antonym and call-site symmetry. Full survey recorded in §9. The final body spelling is `pull from <channel>` and `push <expr> to <channel>`.                                           |
| O14 | Automatic error-stack injection on channel failure                    | Open — **new**. Should a failed `pull` or `push` (as reported by `success == false` and `error_code`) automatically push an entry onto Lale's error stack (as `add error` / `alert error messages` do), or should the user opt in explicitly? Arguments for: uniform visibility. Arguments against (leaning — **no**): a discarded response is an intentional choice (fire-and-forget is a legitimate idiom); auto-injection couples transfer failures to a specific logging mechanism with side effects (memory, output); a polling loop that genuinely expects occasional failures would create log noise; the mandatory `success` field already satisfies the loud-failures invariant — a user who inspects the response cannot miss a failure, and the response is the primary channel. To decide: if any auto-injection, is it per-call opt-in, per-manifest opt-in, or per-kind opt-in?                                                                                                                                                                                                                                                  |
| O15 | Evaluation order of effectful channel operations within an expression | Open — **new**. With `push` now an expression, `f(push a to x, push b to y)` and `pull from adc 1 + pull from adc 2` raise the question of execution order. Lale's existing left-to-right discipline presumably applies; the effectful treatment (§6) already forbids compiler-side reordering. To decide: state left-to-right normatively for channel effects (§5.2 already asserts it, subject to this O-point); specify how short-circuit `and`/`or` interacts with channel operations in their right operands (a `pull` in `a and pull from b` should not execute if `a` is false, matching ordinary effect semantics); confirm that two `pull`/`push` in one expression are sequenced in source order.                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| O16 | Ergonomic access to `sensor_reading.value`                            | Open — **new**. Because `pull` returns an envelope with an optional, enum-wrapped `value`, the common idiom `var raw as u16 in <counts> = pull from adc 1` becomes a multi-line unwrap. Candidates: (a) postfix unwrap operator, e.g. `(pull from adc 1).value!` — fails loudly if absent or wrong variant; (b) method-style, e.g. `(pull from adc 1).as_u16()` returning `u16?`; (c) a checked-pull variant, e.g. `pull! from adc 1` returning the raw value and failing if the transfer is unsuccessful — but this reintroduces the sentinel problem for a different spelling; (d) pattern matching only (`when r.value is some(raw_value::u16(v))`), no sugar. To decide: the ergonomic surface, whether it applies to `actuator_response` too, and whether a "sure-pull" form is desirable or dangerous. Recommended: at least (a) or (b); (c) only if a failure mechanism (error stack? abort?) is defined for it, which interacts with O14. Note that Revision 8 removes `uptime` from this proposal's scope; the strongest motivating case for cheap unwrap is gone, but the cost remains real for device reads (ADC, barometer, etc.). |
| O17 | ~~`uptime` hook adaptation to `sensor_reading`~~                      | **Closed (Revision 8) — no longer applicable.** `uptime` is not a channel kind (§1, §2), so there is no `pull from uptime` and no hook to adapt. `__lale_read_uptime()` remains as-is (LDP-0002). The `.uptime` _field_ on envelopes is filled by the hook via `__lale_read_uptime()` (§6) — a completion timestamp, not a channel read. The O-number is retained so later documents can reference it; do not re-use.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |

---
