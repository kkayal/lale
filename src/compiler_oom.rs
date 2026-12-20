//! Compiler out-of-memory reporting and the hidden test injection
//! (LDP-0003 C4-7 / implementation-plan Phase 10).
//!
//! A compiler allocation that cannot be served must end the run with a clear,
//! fixed message and a defined non-zero status instead of Rust's default
//! allocator abort. The `lale` binary installs a global allocator wrapper that
//! calls [`note_allocation`] before every request and [`report_out_of_memory`]
//! when the request returns null.
//!
//! Reporting runs **inside the allocator**, so it must not allocate itself:
//! the message pieces are static strings written straight to stderr, and no
//! code runs between the failure and the process exit.
//!
//! # Test injection
//!
//! Two hidden environment variables make the failure testable without asking
//! the OS for gigabytes of memory:
//!
//! - `LALE_COMPILER_OOM_AT=<n>` — fail the *n*-th counted allocation after
//!   arming (1-based). Read once at the start of `main`.
//! - `LALE_COMPILER_OOM_PHASE=<substring>` — count only allocations made while
//!   the active [`PhaseGuard`] label contains the substring. Without it every
//!   allocation after arming is counted.
//!
//! The variables are a test hook, not a user feature: they are not listed in
//! `--help`.

use std::cell::{Cell, RefCell};
use std::io::Write;

/// The exit status used for a compiler out-of-memory failure. It matches the
/// CLI's general error status, so a script treating any non-zero status as a
/// failed compilation keeps working.
pub const COMPILER_OOM_EXIT_CODE: i32 = 1;

const OOM_PREFIX: &[u8] = b"out of memory while compiling";
const OOM_SUFFIX: &[u8] = b"; the compiler cannot continue\n";

thread_local! {
  /// Injection countdown: `Some(0)` fires on the next counted allocation.
  static FAILURES_LEFT: Cell<Option<u64>> = const { Cell::new(None) };
  /// When set, only phases whose label contains this substring are counted.
  static PHASE_FILTER: RefCell<Option<String>> = const { RefCell::new(None) };
  /// The current compilation phase, named in the message.
  static ACTIVE_PHASE: Cell<Option<&'static str>> = const { Cell::new(None) };
  /// Re-entrancy guard: reporting must never trigger reporting again.
  static REPORTING: Cell<bool> = const { Cell::new(false) };
}

/// Arms the hidden OOM injection from the test environment.
///
/// Called once at the start of `main`, before argument parsing allocates.
/// An unset or malformed variable leaves the injection disarmed.
pub fn arm_from_env() {
  let Ok(at) = std::env::var("LALE_COMPILER_OOM_AT") else {
    return;
  };
  let Ok(index) = at.trim().parse::<u64>() else {
    return;
  };
  if index == 0 {
    return;
  }
  let phase_filter = std::env::var("LALE_COMPILER_OOM_PHASE");
  if let Ok(filter) = phase_filter
    && !filter.is_empty()
  {
    PHASE_FILTER.with(|cell| *cell.borrow_mut() = Some(filter));
  }
  FAILURES_LEFT.with(|cell| cell.set(Some(index - 1)));
}

/// The compilation phase currently active on this thread, if any.
pub fn active_phase() -> Option<&'static str> {
  ACTIVE_PHASE.with(Cell::get)
}

/// Called by the global allocator before every allocation request.
///
/// When the hidden injection fires, this reports the failure and exits; it
/// never returns to the allocator in that case.
#[inline]
pub fn note_allocation() {
  if REPORTING.with(Cell::get) {
    return;
  }
  let in_selected_phase = PHASE_FILTER.with(|filter| {
    let borrowed = filter.borrow();
    match borrowed.as_deref() {
      None => true,
      Some(token) => {
        ACTIVE_PHASE.with(|phase| phase.get().is_some_and(|active| active.contains(token)))
      }
    }
  });
  if !in_selected_phase {
    return;
  }
  let fire = FAILURES_LEFT.with(|left| match left.get() {
    Some(0) => {
      left.set(None);
      true
    }
    Some(remaining) => {
      left.set(Some(remaining - 1));
      false
    }
    None => false,
  });
  if fire {
    report_out_of_memory(active_phase());
  }
}

/// Report a compiler allocation failure and terminate the process.
///
/// Writes a fixed message to stderr without allocating and exits with
/// [`COMPILER_OOM_EXIT_CODE`]. When `phase` is present, the message names it
/// in parentheses. If reporting itself fails (a closed stderr, or a failure
/// while reporting), reporting is attempted once: a second failure aborts
/// rather than recursing.
pub fn report_out_of_memory(phase: Option<&'static str>) -> ! {
  if REPORTING.with(Cell::get) {
    std::process::abort();
  }
  REPORTING.with(|cell| cell.set(true));
  let mut stderr = std::io::stderr();
  let written = stderr.write_all(OOM_PREFIX).and_then(|()| {
    if let Some(phase) = phase {
      stderr.write_all(b" (")?;
      stderr.write_all(phase.as_bytes())?;
      stderr.write_all(b")")?;
    }
    stderr.write_all(OOM_SUFFIX)
  });
  if written.is_err() {
    // A closed stderr must not hide the failure: the exit status still
    // signals it, and the process terminates immediately below.
  }
  std::process::exit(COMPILER_OOM_EXIT_CODE);
}

/// A scope that names the compilation phase for OOM reporting.
///
/// Nested guards restore the previous phase on drop, so an inner fold keeps
/// its own label while a surrounding phase stays active.
pub struct PhaseGuard {
  previous: Option<&'static str>,
}

impl PhaseGuard {
  /// Enter `phase` for the lifetime of the returned guard.
  ///
  /// A nested guard **keeps the outer phase**: the enclosing step is the one
  /// that explains the allocation, so a read inside a fold reports the fold.
  pub fn enter(phase: &'static str) -> Self {
    let previous = ACTIVE_PHASE.with(|cell| {
      let previous = cell.get();
      if previous.is_none() {
        cell.set(Some(phase));
      }
      previous
    });
    Self { previous }
  }
}

impl Drop for PhaseGuard {
  fn drop(&mut self) {
    // Only restore when this guard set the phase; a nested guard that kept an
    // outer phase must leave that phase in place.
    if self.previous.is_none() {
      ACTIVE_PHASE.with(|cell| cell.set(None));
    }
  }
}
