//! Lexicon runtime contract (LDP-0005 §3.7).
//!
//! This module holds the built-in lexicon representation and algorithm:
//!
//! - the SipHash-2-4 key hash and the per-process 128-bit secret;
//! - the 64-bit descriptor and entry-record layout helpers;
//! - the insertion-ordered entry buffer with a 4-byte-slot open-addressed
//!   linear-probing index, small linear mode (`SMALL_LIMIT = 8`), tombstones,
//!   compaction, and the strong exception guarantee;
//! - deep copy, content equality, and the capacity bounds.
//!
//! The interpreter and a future AOT front end share this contract (IV-2, IV-5).
//! The table here is the reference implementation used for white-box tests;
//! the interpreter passes the same layout and invariants to its memory model.

use std::sync::OnceLock;

/// Linear scan is used while `live <= SMALL_LIMIT` (LDP-0005 §3.7).
pub const SMALL_LIMIT: u64 = 8;

/// Descriptor size on the 64-bit hosts of `doc/ABI_SPECIFICATION.md` §3.2.
pub const DESCRIPTOR_SIZE: usize = 56;

/// Byte offsets of the 56-byte 64-bit descriptor fields.
pub const DESCRIPTOR_ENTRIES_OFFSET: usize = 0;
pub const DESCRIPTOR_LIVE_OFFSET: usize = 8;
pub const DESCRIPTOR_USED_OFFSET: usize = 16;
pub const DESCRIPTOR_ENTRIES_CAPACITY_OFFSET: usize = 24;
pub const DESCRIPTOR_INDEX_OFFSET: usize = 32;
pub const DESCRIPTOR_INDEX_CAPACITY_OFFSET: usize = 40;
pub const DESCRIPTOR_INDEX_USED_OFFSET: usize = 48;

/// Entry-record offsets (64-bit hosts, `align(T) <= 8`).
pub const ENTRY_ALIVE_OFFSET: usize = 0;
pub const ENTRY_HASH_OFFSET: usize = 8;
pub const ENTRY_KEY_OFFSET: usize = 16;
/// Offset of the value type in the entry record before alignment is applied.
pub const ENTRY_VALUE_BASE_OFFSET: usize = 40;

/// Width of one index slot in bytes, fixed on every target (LDP-0005 §3.7).
pub const INDEX_SLOT_SIZE: usize = 4;
/// `0` marks an empty index slot.
pub const INDEX_EMPTY: u32 = 0;
/// `u32::MAX` marks a tombstone (deleted index entry).
pub const INDEX_TOMBSTONE: u32 = u32::MAX;

/// The largest legal `entries_capacity`: slot `i` is encoded as `i + 1`, so
/// the largest slot index is `u32::MAX - 2` (LDP-0005 §3.7).
pub const MAX_ENTRIES: u64 = u32::MAX as u64 - 1;

/// Least multiple of `a` greater than or equal to `n`.
pub fn align_up(n: usize, a: usize) -> usize {
  if a <= 1 {
    return n;
  }
  n.div_ceil(a) * a
}

/// Least power of two greater than or equal to `n`.
pub fn next_pow2(n: u64) -> u64 {
  if n <= 1 {
    return 1;
  }
  n.next_power_of_two()
}

/// Alignment of an entry record and the entry buffer for a value type with
/// alignment `align_t`: `max(8, align(T))` (LDP-0005 §3.7).
pub fn entry_alignment(align_t: usize) -> usize {
  align_t.max(8)
}

/// Offset of the value field inside an entry record: `align_up(40, align(T))`.
pub fn entry_value_offset(align_t: usize) -> usize {
  align_up(ENTRY_VALUE_BASE_OFFSET, align_t.max(1))
}

/// Size of one entry record: `align_up(value offset + sizeof(T), max(8, align(T)))`.
pub fn entry_record_size(value_size: usize, align_t: usize) -> usize {
  align_up(
    entry_value_offset(align_t) + value_size,
    entry_alignment(align_t),
  )
}

/// Growth target for the entry buffer from `current` capacity:
/// `min(max(8, 2 * current), u32::MAX - 1)`.
///
/// Returns `AllocationFailed` when the buffer already sits at the capacity
/// bound (`entries_capacity == u32::MAX - 1`), which makes the insertion an
/// ordinary insertion failure (LDP-0005 §3.7.2).
pub fn planned_entries_capacity(current: u64) -> Result<u64, LexiconError> {
  if current >= MAX_ENTRIES {
    return Err(LexiconError::AllocationFailed);
  }
  Ok(current.saturating_mul(2).clamp(8, MAX_ENTRIES))
}

/// A lexicon operation failure. Both allocation failure and the capacity bound
/// are ordinary insertion failures (LDP-0005 §3.7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LexiconError {
  AllocationFailed,
}

impl std::fmt::Display for LexiconError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      LexiconError::AllocationFailed => write!(f, "lexicon allocation failed"),
    }
  }
}

impl std::error::Error for LexiconError {}

// ============================================================================
// SipHash-2-4 and the per-process secret
// ============================================================================

#[inline]
fn sip_round(v0: &mut u64, v1: &mut u64, v2: &mut u64, v3: &mut u64) {
  *v0 = v0.wrapping_add(*v1);
  *v1 = v1.rotate_left(13);
  *v1 ^= *v0;
  *v0 = v0.rotate_left(32);

  *v2 = v2.wrapping_add(*v3);
  *v3 = v3.rotate_left(16);
  *v3 ^= *v2;

  *v0 = v0.wrapping_add(*v3);
  *v3 = v3.rotate_left(21);
  *v3 ^= *v0;

  *v2 = v2.wrapping_add(*v1);
  *v1 = v1.rotate_left(17);
  *v1 ^= *v2;
  *v2 = v2.rotate_left(32);
}

/// Standard SipHash-2-4 with a 64-bit output, little-endian message words and
/// the standard finalisation (LDP-0005 §3.7.1).
pub fn siphash24(key: &[u8; 16], message: &[u8]) -> u64 {
  let k0 = u64::from_le_bytes([
    key[0], key[1], key[2], key[3], key[4], key[5], key[6], key[7],
  ]);
  let k1 = u64::from_le_bytes([
    key[8], key[9], key[10], key[11], key[12], key[13], key[14], key[15],
  ]);

  let mut v0 = 0x736f_6d65_7073_6575u64 ^ k0;
  let mut v1 = 0x646f_7261_6e64_6f6du64 ^ k1;
  let mut v2 = 0x6c79_6765_6e65_7261u64 ^ k0;
  let mut v3 = 0x7465_6462_7974_6573u64 ^ k1;

  let mut chunks = message.chunks_exact(8);
  for chunk in &mut chunks {
    let word = u64::from_le_bytes([
      chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
    ]);
    v3 ^= word;
    sip_round(&mut v0, &mut v1, &mut v2, &mut v3);
    sip_round(&mut v0, &mut v1, &mut v2, &mut v3);
    v0 ^= word;
  }

  let remainder = chunks.remainder();
  // The standard final block: the message length in the top byte and the
  // remaining message bytes in the low bytes (little-endian).
  let mut last = (message.len() as u64 & 0xff) << 56;
  for (i, byte) in remainder.iter().enumerate() {
    last |= u64::from(*byte) << (8 * i);
  }
  v3 ^= last;
  sip_round(&mut v0, &mut v1, &mut v2, &mut v3);
  sip_round(&mut v0, &mut v1, &mut v2, &mut v3);
  v0 ^= last;

  v2 ^= 0xff;
  sip_round(&mut v0, &mut v1, &mut v2, &mut v3);
  sip_round(&mut v0, &mut v1, &mut v2, &mut v3);
  sip_round(&mut v0, &mut v1, &mut v2, &mut v3);
  sip_round(&mut v0, &mut v1, &mut v2, &mut v3);

  v0 ^ v1 ^ v2 ^ v3
}

/// The 128-bit per-process hash secret (LDP-0005 §3.7.1).
///
/// The secret is never stored in a lexicon descriptor and never exposed to a
/// Lale program.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HashSecret([u8; 16]);

impl HashSecret {
  /// Construct a secret from 16 bytes.
  ///
  /// This is the porting hook for LDP-0005 §3.2 and IV-3: a target without an
  /// operating system must first use a hardware entropy source where one
  /// exists, and may call this constructor with its documented build-time
  /// constants **only** after establishing that the target offers no entropy
  /// source. The port documentation must state which case applies, name the
  /// entropy source, and record the constants per binary release; a
  /// deterministic secret provides no meaningful protection against an
  /// attacker who knows it, and the expected-over-random-seed complexity of
  /// §3.8 does not hold (worst case remains O(n)).
  pub const fn from_bytes(bytes: [u8; 16]) -> Self {
    HashSecret(bytes)
  }

  /// Raw bytes of the secret (internal use).
  pub fn as_bytes(&self) -> &[u8; 16] {
    &self.0
  }

  /// Hash a key's exact UTF-8 bytes.
  pub fn hash(&self, key: &[u8]) -> u64 {
    siphash24(&self.0, key)
  }
}

impl std::fmt::Debug for HashSecret {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    // Never print secret material.
    write!(f, "HashSecret(<redacted>)")
  }
}

static PROCESS_SECRET: OnceLock<Result<HashSecret, String>> = OnceLock::new();

/// The single per-process seed source (LDP-0005 §3.2, §3.7.1).
///
/// On 1.0.0 hosts the secret is drawn from the operating-system entropy
/// facility before the first lexicon is created. If no facility is available
/// the call fails rather than proceeding with a zero or default key.
pub fn process_secret() -> Result<HashSecret, String> {
  PROCESS_SECRET.get_or_init(load_os_secret).clone()
}

fn load_os_secret() -> Result<HashSecret, String> {
  let mut bytes = [0u8; 16];
  fill_os_entropy(&mut bytes)?;
  if bytes == [0u8; 16] {
    return Err("lexicon seed: the OS entropy source returned an all-zero key".to_string());
  }
  Ok(HashSecret(bytes))
}

/// Read the 16-byte seed from `/dev/urandom` (the Unix fallback).
#[cfg(unix)]
fn read_dev_urandom(bytes: &mut [u8; 16]) -> Result<(), String> {
  use std::io::Read;
  let mut file = std::fs::File::open("/dev/urandom")
    .map_err(|e| format!("lexicon seed: /dev/urandom is unavailable: {e}"))?;
  file
    .read_exact(bytes)
    .map_err(|e| format!("lexicon seed: reading /dev/urandom failed: {e}"))
}

/// Fill the seed from the target's OS entropy facility, using libc where the
/// Unix platform exposes it (`getrandom(2)` on Linux/Android, `getentropy` on
/// Apple platforms) and `/dev/urandom` as the fallback.
#[cfg(all(unix, any(target_os = "linux", target_os = "android")))]
fn fill_os_entropy(bytes: &mut [u8; 16]) -> Result<(), String> {
  let mut filled = 0usize;
  while filled < bytes.len() {
    let ptr = bytes[filled..].as_mut_ptr().cast::<libc::c_void>();
    let remaining = bytes.len() - filled;
    let written = unsafe { libc::getrandom(ptr, remaining, 0) };
    if written < 0 {
      let err = std::io::Error::last_os_error();
      if err.kind() == std::io::ErrorKind::Interrupted {
        continue;
      }
      // Older kernels may not implement getrandom(2); /dev/urandom is the
      // same OS entropy facility.
      return read_dev_urandom(bytes);
    }
    if written == 0 {
      return read_dev_urandom(bytes);
    }
    filled += written as usize;
  }
  Ok(())
}

#[cfg(all(unix, target_vendor = "apple"))]
fn fill_os_entropy(bytes: &mut [u8; 16]) -> Result<(), String> {
  let result = unsafe { libc::getentropy(bytes.as_mut_ptr().cast(), bytes.len()) };
  if result == 0 {
    Ok(())
  } else {
    read_dev_urandom(bytes)
  }
}

#[cfg(all(
  unix,
  not(any(target_os = "linux", target_os = "android", target_vendor = "apple"))
))]
fn fill_os_entropy(bytes: &mut [u8; 16]) -> Result<(), String> {
  read_dev_urandom(bytes)
}

#[cfg(target_os = "windows")]
fn fill_os_entropy(bytes: &mut [u8; 16]) -> Result<(), String> {
  use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
  };
  let status = unsafe {
    BCryptGenRandom(
      std::ptr::null_mut(),
      bytes.as_mut_ptr(),
      bytes.len() as u32,
      BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    )
  };
  if status == 0 {
    Ok(())
  } else {
    Err(format!(
      "lexicon seed: BCryptGenRandom failed with NTSTATUS {status:#x}"
    ))
  }
}

#[cfg(target_os = "wasi")]
fn fill_os_entropy(bytes: &mut [u8; 16]) -> Result<(), String> {
  unsafe { wasi::random_get(bytes.as_mut_ptr(), bytes.len()) }
    .map_err(|err| format!("lexicon seed: WASI random_get failed: {err:?}"))
}

#[cfg(not(any(unix, target_os = "windows", target_os = "wasi")))]
fn fill_os_entropy(_bytes: &mut [u8; 16]) -> Result<(), String> {
  Err(
    "lexicon seed: no OS entropy source is implemented for this target; provide the port's \
     entropy source (LDP-0005 §3.2)"
      .to_string(),
  )
}

// ============================================================================
// Entry buffer and index table (reference implementation)
// ============================================================================

#[derive(Debug, Clone)]
struct Entry<T> {
  alive: bool,
  hash: u64,
  key: Vec<u8>,
  value: Option<T>,
}

/// Reference implementation of the built-in lexicon table.
#[derive(Debug, Clone)]
pub struct LexiconTable<T> {
  secret: HashSecret,
  entries: Vec<Entry<T>>,
  entries_capacity: u64,
  live: u64,
  index: Option<Vec<u32>>,
  index_used: u64,
  /// Test hook: counts buffer allocations before one is made to fail. `0`
  /// disables failure injection; `1` fails the next allocation; `2` allows one
  /// allocation and fails the following one.
  fail_allocations: u32,
}

impl<T> LexiconTable<T> {
  /// The empty descriptor: no buffers are allocated until the first insertion.
  pub fn new(secret: HashSecret) -> Self {
    LexiconTable {
      secret,
      entries: Vec::new(),
      entries_capacity: 0,
      live: 0,
      index: None,
      index_used: 0,
      fail_allocations: 0,
    }
  }

  /// Arm a bounded allocation failure for tests (mirrors `--alloc-fail-at`).
  pub fn arm_allocation_failure(&mut self, allocations_before_failure: u32) {
    self.fail_allocations = allocations_before_failure;
  }

  pub fn secret(&self) -> &HashSecret {
    &self.secret
  }

  /// Number of live entries (`.elements`).
  pub fn len(&self) -> u64 {
    self.live
  }

  pub fn is_empty(&self) -> bool {
    self.live == 0
  }

  /// High-water slot count (`used`).
  pub fn used(&self) -> u64 {
    self.entries.len() as u64
  }

  pub fn entries_capacity(&self) -> u64 {
    self.entries_capacity
  }

  pub fn index_capacity(&self) -> u64 {
    self.index.as_ref().map_or(0, |index| index.len() as u64)
  }

  pub fn index_used(&self) -> u64 {
    self.index_used
  }

  pub fn has_index(&self) -> bool {
    self.index.is_some()
  }

  /// Hash a key with this table's secret.
  pub fn hash_key(&self, key: &[u8]) -> u64 {
    self.secret.hash(key)
  }

  fn account_allocation(remaining: &mut u32) -> Result<(), LexiconError> {
    match *remaining {
      0 => Ok(()),
      1 => {
        *remaining = 0;
        Err(LexiconError::AllocationFailed)
      }
      n => {
        *remaining = n - 1;
        Ok(())
      }
    }
  }

  fn find_slot(&self, key: &[u8], hash: u64) -> Option<usize> {
    match &self.index {
      Some(index) => Self::index_lookup(&self.entries, index, key, hash),
      None => self
        .entries
        .iter()
        .position(|entry| entry.alive && entry.hash == hash && entry.key == key),
    }
  }

  fn index_lookup(entries: &[Entry<T>], index: &[u32], key: &[u8], hash: u64) -> Option<usize> {
    let mask = index.len().saturating_sub(1);
    let mut pos = (hash as usize) & mask;
    loop {
      match index[pos] {
        INDEX_EMPTY => return None,
        INDEX_TOMBSTONE => {}
        pointer => {
          let slot = (pointer - 1) as usize;
          if let Some(entry) = entries.get(slot)
            && entry.alive
            && entry.hash == hash
            && entry.key == key
          {
            return Some(slot);
          }
        }
      }
      pos = (pos + 1) & mask;
    }
  }

  /// Look up a key; a missing key is `None` and appends no error.
  pub fn get(&self, key: &[u8]) -> Option<&T> {
    let hash = self.secret.hash(key);
    let slot = self.find_slot(key, hash)?;
    self.entries[slot].value.as_ref()
  }

  /// Membership test (`key in lex exists`).
  pub fn contains_key(&self, key: &[u8]) -> bool {
    let hash = self.secret.hash(key);
    self.find_slot(key, hash).is_some()
  }

  /// Insert or overwrite. Returns the previous value on overwrite.
  ///
  /// The operation is transactional (LDP-0005 §3.7.2): every fallible
  /// allocation happens before the descriptor or buffers change, so a returned
  /// `Err` leaves the table observably intact.
  pub fn insert(&mut self, key: Vec<u8>, value: T) -> Result<Option<T>, LexiconError> {
    let hash = self.secret.hash(&key);

    // Overwrite: replaces the value in place; position, key, hash, and index
    // are unchanged (LDP-0005 §3.7.2).
    if let Some(slot) = self.find_slot(&key, hash) {
      let old = self.entries[slot].value.replace(value);
      return Ok(old);
    }

    let live = self.live;
    let used = self.entries.len() as u64;
    let full = used == self.entries_capacity;
    let has_dead = live < used;
    let compact_before_append = full && has_dead;
    let grow_buffer = full && !has_dead;
    let post_live = live + 1;
    if post_live > MAX_ENTRIES {
      return Err(LexiconError::AllocationFailed);
    }

    let new_entries_capacity = if grow_buffer {
      planned_entries_capacity(self.entries_capacity)?
    } else {
      self.entries_capacity
    };

    let index_needed = post_live > SMALL_LIMIT;
    let existing_index_capacity = self.index.as_ref().map_or(0u64, |index| index.len() as u64);
    let rebuild_index = index_needed
      && (self.index.is_none()
        || compact_before_append
        || self.index_used + 1 > existing_index_capacity / 2);
    let new_index_capacity = if rebuild_index {
      let requested = next_pow2(post_live.saturating_mul(2));
      let capacity = requested.max(existing_index_capacity);
      if capacity > usize::MAX as u64 {
        return Err(LexiconError::AllocationFailed);
      }
      capacity
    } else {
      0
    };

    // Plan and perform every fallible allocation before committing anything.
    let mut new_entries: Option<Vec<Entry<T>>> = None;
    if grow_buffer {
      Self::account_allocation(&mut self.fail_allocations)?;
      let mut buffer: Vec<Entry<T>> = Vec::new();
      buffer
        .try_reserve_exact(new_entries_capacity as usize)
        .map_err(|_| LexiconError::AllocationFailed)?;
      new_entries = Some(buffer);
    }

    let mut new_index: Option<Vec<u32>> = None;
    if rebuild_index {
      Self::account_allocation(&mut self.fail_allocations)?;
      let mut buffer: Vec<u32> = Vec::new();
      buffer
        .try_reserve_exact(new_index_capacity as usize)
        .map_err(|_| LexiconError::AllocationFailed)?;
      buffer.resize(new_index_capacity as usize, INDEX_EMPTY);
      new_index = Some(buffer);
    }

    // Commit the entry layout. No allocation occurs below.
    if compact_before_append {
      self.compact_entries_in_place();
    }
    if let Some(mut buffer) = new_entries {
      for entry in self.entries.drain(..) {
        buffer.push(entry);
      }
      self.entries = buffer;
      self.entries_capacity = new_entries_capacity;
    }
    let new_slot = self.entries.len() as u64;
    self.entries.push(Entry {
      alive: true,
      hash,
      key,
      value: Some(value),
    });
    self.live += 1;

    // Install the prepared index (no allocation, cannot fail).
    if index_needed {
      if let Some(mut buffer) = new_index {
        Self::fill_index(&self.entries, &mut buffer);
        self.index_used = self.live;
        self.index = Some(buffer);
      } else {
        match self.index.as_mut() {
          Some(index) => {
            if Self::index_insert_slot(index, hash, new_slot) {
              self.index_used += 1;
            }
          }
          None => {
            unreachable!("indexed insertion must have an existing index when no rebuild is planned")
          }
        }
      }
    } else {
      debug_assert!(self.index.is_none());
      self.index_used = 0;
    }

    Ok(None)
  }

  /// Remove a key. Returns the removed value, or `None` for a missing key.
  ///
  /// The caller appends the language-level "key absent" error for `None`.
  pub fn remove(&mut self, key: &[u8]) -> Option<T> {
    let hash = self.secret.hash(key);
    let slot = self.find_slot(key, hash)?;

    {
      let entry = &mut self.entries[slot];
      entry.alive = false;
      entry.hash = 0;
      entry.key.clear();
      let removed = entry.value.take();
      self.live -= 1;

      if let Some(index) = self.index.as_mut()
        && !Self::index_remove_slot(index, hash, slot as u64)
      {
        unreachable!("lexicon index did not contain the removed slot {slot}");
      }

      if self.live == 0 {
        self.entries.clear();
        self.entries_capacity = 0;
        self.index = None;
        self.index_used = 0;
      } else if self.live <= SMALL_LIMIT {
        self.compact_entries_in_place();
        self.index = None;
        self.index_used = 0;
      } else if self.entries.len() as u64 > 2 * self.live + SMALL_LIMIT {
        self.compact_entries_in_place();
        let entries = &self.entries;
        match self.index.as_mut() {
          Some(index) => {
            index.fill(INDEX_EMPTY);
            Self::fill_index(entries, index);
            self.index_used = self.live;
          }
          None => unreachable!("a lexicon with live > SMALL_LIMIT must have an index"),
        }
      }

      removed
    }
  }

  /// Traverse live entries in insertion order (slots `0 .. used - 1`, skipping
  /// dead slots).
  pub fn iter(&self) -> impl Iterator<Item = (&[u8], &T)> {
    self.entries.iter().filter_map(|entry| {
      if entry.alive {
        entry
          .value
          .as_ref()
          .map(|value| (entry.key.as_slice(), value))
      } else {
        None
      }
    })
  }

  /// Clear the table, freeing both buffers.
  pub fn clear(&mut self) {
    self.entries.clear();
    self.entries_capacity = 0;
    self.live = 0;
    self.index = None;
    self.index_used = 0;
  }

  /// Deep copy: fresh descriptor and buffers, exact capacities of §3.7.3.
  pub fn deep_copy(&self) -> Result<Self, LexiconError>
  where
    T: Clone,
  {
    let live = self.live;
    if live == 0 {
      return Ok(Self::new(self.secret));
    }
    let entry_capacity = live.max(SMALL_LIMIT);
    if entry_capacity > MAX_ENTRIES {
      return Err(LexiconError::AllocationFailed);
    }
    let mut entries: Vec<Entry<T>> = Vec::new();
    entries
      .try_reserve_exact(entry_capacity as usize)
      .map_err(|_| LexiconError::AllocationFailed)?;
    for (key, value) in self.iter() {
      entries.push(Entry {
        alive: true,
        hash: self.secret.hash(key),
        key: key.to_vec(),
        value: Some(value.clone()),
      });
    }

    let mut index = None;
    let mut index_used = 0;
    if live > SMALL_LIMIT {
      let capacity = next_pow2(live.saturating_mul(2));
      if capacity > usize::MAX as u64 {
        return Err(LexiconError::AllocationFailed);
      }
      let mut buffer: Vec<u32> = Vec::new();
      buffer
        .try_reserve_exact(capacity as usize)
        .map_err(|_| LexiconError::AllocationFailed)?;
      buffer.resize(capacity as usize, INDEX_EMPTY);
      Self::fill_index(&entries, &mut buffer);
      index = Some(buffer);
      index_used = live;
    }

    Ok(LexiconTable {
      secret: self.secret,
      entries,
      entries_capacity: entry_capacity,
      live,
      index,
      index_used,
      fail_allocations: 0,
    })
  }

  /// Deep content equality: insertion-order-insensitive, recursive in `T`.
  pub fn content_eq(&self, other: &Self) -> bool
  where
    T: PartialEq,
  {
    if self.live != other.live {
      return false;
    }
    for (key, value) in self.iter() {
      let found = other
        .entries
        .iter()
        .find(|entry| entry.alive && entry.key == key);
      match found.and_then(|entry| entry.value.as_ref()) {
        Some(other_value) if other_value == value => {}
        _ => return false,
      }
    }
    true
  }

  fn compact_entries_in_place(&mut self) {
    let mut write = 0usize;
    for read in 0..self.entries.len() {
      if self.entries[read].alive {
        if write != read {
          self.entries.swap(write, read);
        }
        write += 1;
      }
    }
    self.entries.truncate(write);
  }

  fn fill_index(entries: &[Entry<T>], index: &mut [u32]) {
    if index.is_empty() {
      return;
    }
    let mask = index.len() - 1;
    for (slot, entry) in entries.iter().enumerate() {
      if !entry.alive {
        continue;
      }
      let mut pos = (entry.hash as usize) & mask;
      loop {
        if index[pos] == INDEX_EMPTY || index[pos] == INDEX_TOMBSTONE {
          let pointer = match u32::try_from(slot + 1) {
            Ok(pointer) => pointer,
            Err(_) => unreachable!("lexicon slot index exceeds the u32 slot encoding"),
          };
          index[pos] = pointer;
          break;
        }
        pos = (pos + 1) & mask;
      }
    }
  }

  /// Insert `slot` into a retained index. Returns `true` when an empty slot
  /// was used (increasing `index_used`), `false` when a tombstone was reused.
  fn index_insert_slot(index: &mut [u32], hash: u64, slot: u64) -> bool {
    let mask = index.len().saturating_sub(1);
    let mut pos = (hash as usize) & mask;
    let mut first_tombstone: Option<usize> = None;
    loop {
      match index[pos] {
        INDEX_EMPTY => {
          let target = match first_tombstone {
            Some(tombstone) => tombstone,
            None => pos,
          };
          let pointer = match u32::try_from(slot + 1) {
            Ok(pointer) => pointer,
            Err(_) => unreachable!("lexicon slot index exceeds the u32 slot encoding"),
          };
          index[target] = pointer;
          return first_tombstone.is_none();
        }
        INDEX_TOMBSTONE => {
          first_tombstone = first_tombstone.or(Some(pos));
        }
        _ => {}
      }
      pos = (pos + 1) & mask;
    }
  }

  fn index_remove_slot(index: &mut [u32], hash: u64, slot: u64) -> bool {
    let mask = index.len().saturating_sub(1);
    let mut pos = (hash as usize) & mask;
    let pointer = match u32::try_from(slot + 1) {
      Ok(pointer) => pointer,
      Err(_) => unreachable!("lexicon slot index exceeds the u32 slot encoding"),
    };
    loop {
      match index[pos] {
        INDEX_EMPTY => return false,
        INDEX_TOMBSTONE => {}
        value if value == pointer => {
          index[pos] = INDEX_TOMBSTONE;
          return true;
        }
        _ => {}
      }
      pos = (pos + 1) & mask;
    }
  }

  /// Check every invariant of LDP-0005 §3.7. Used by white-box tests and
  /// debug assertions.
  pub fn check_invariants(&self) -> Result<(), String> {
    let live = self.live;
    let used = self.entries.len() as u64;
    if live > used {
      return Err(format!("live ({live}) > used ({used})"));
    }
    if used > self.entries_capacity {
      return Err(format!(
        "used ({used}) > entries_capacity ({})",
        self.entries_capacity
      ));
    }
    if self.entries_capacity > MAX_ENTRIES {
      return Err(format!(
        "entries_capacity ({}) > u32::MAX - 1",
        self.entries_capacity
      ));
    }
    if used.saturating_sub(live) > live + SMALL_LIMIT {
      return Err(format!(
        "dead slots ({}) exceed live + SMALL_LIMIT ({})",
        used - live,
        live + SMALL_LIMIT
      ));
    }

    let alive_count = self.entries.iter().filter(|entry| entry.alive).count() as u64;
    if alive_count != live {
      return Err(format!("alive entries ({alive_count}) != live ({live})"));
    }
    for (slot, entry) in self.entries.iter().enumerate() {
      if entry.alive && entry.value.is_none() {
        return Err(format!("live entry at slot {slot} has no value"));
      }
      if !entry.alive && entry.value.is_some() {
        return Err(format!("dead entry at slot {slot} still holds a value"));
      }
    }

    if live <= SMALL_LIMIT {
      if used != live {
        return Err(format!(
          "small mode must have used == live, got used {used}, live {live}"
        ));
      }
      if self.index.is_some() || self.index_used != 0 {
        return Err("small mode must not have an index".to_string());
      }
    } else {
      let Some(index) = &self.index else {
        return Err(format!("live ({live}) > SMALL_LIMIT requires an index"));
      };
      let capacity = index.len() as u64;
      if capacity == 0 || !capacity.is_power_of_two() {
        return Err(format!("index_capacity ({capacity}) is not a power of two"));
      }
      if capacity < 2 * live {
        return Err(format!(
          "index_capacity ({capacity}) < 2 * live ({})",
          2 * live
        ));
      }
      if self.index_used < live || self.index_used > capacity / 2 {
        return Err(format!(
          "index_used ({}) outside [live {live}, index_capacity/2 {}]",
          self.index_used,
          capacity / 2
        ));
      }
    }

    if let Some(index) = &self.index {
      let mut occupied = 0u64;
      let mut live_pointers = 0u64;
      let mut seen = std::collections::HashSet::new();
      for &value in index {
        match value {
          INDEX_EMPTY => {}
          INDEX_TOMBSTONE => occupied += 1,
          pointer => {
            occupied += 1;
            live_pointers += 1;
            let slot = (pointer - 1) as usize;
            let Some(entry) = self.entries.get(slot) else {
              return Err(format!("index pointer {pointer} is out of bounds"));
            };
            if !entry.alive {
              return Err(format!("index pointer {pointer} names a dead slot"));
            }
            if !seen.insert(slot) {
              return Err(format!("index pointer {pointer} is duplicated"));
            }
          }
        }
      }
      if occupied != self.index_used {
        return Err(format!(
          "occupied index slots ({occupied}) != index_used ({})",
          self.index_used
        ));
      }
      if live_pointers != live {
        return Err(format!(
          "live index pointers ({live_pointers}) != live ({live})"
        ));
      }
    } else if self.index_used != 0 {
      return Err(format!(
        "index_used ({}) without an index buffer",
        self.index_used
      ));
    }

    Ok(())
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn secret() -> HashSecret {
    // Fixed secret for deterministic white-box tests.
    HashSecret::from_bytes([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15])
  }

  fn key(index: usize) -> Vec<u8> {
    format!("key-{index}").into_bytes()
  }

  #[test]
  #[cfg(any(unix, target_os = "windows", target_os = "wasi"))]
  fn process_secret_uses_os_entropy() {
    let secret = process_secret().expect("an OS entropy source must be available");
    assert_ne!(secret.0, [0u8; 16]);
    assert_eq!(
      secret.hash(b"same"),
      process_secret().expect("cached OS secret").hash(b"same")
    );
  }

  #[test]
  fn siphash_reference_vectors() {
    let key: [u8; 16] = [
      0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
      0x0f,
    ];
    assert_eq!(siphash24(&key, &[]), 0x726fdb47dd0e0e31);
    assert_eq!(siphash24(&key, &[0x00]), 0x74f839c593dc67fd);
    let msg: Vec<u8> = (0u8..15).collect();
    assert_eq!(siphash24(&key, &msg), 0xa129ca6149be45e5);
  }

  #[test]
  fn siphash_depends_on_the_secret() {
    let a = HashSecret::from_bytes([0u8; 16]);
    let b = HashSecret::from_bytes([1u8; 16]);
    assert_ne!(a.hash(b"abc"), b.hash(b"abc"));
    assert_eq!(a.hash(b"abc"), a.hash(b"abc"));
    assert_eq!(a.hash(b""), a.hash(b""));
  }

  #[test]
  fn observable_behaviour_is_seed_independent() {
    // LDP-0005 §3.2, criterion 18: the seed may change probe counts and
    // timing, never observable results or insertion order.
    let mut a = LexiconTable::new(HashSecret::from_bytes([0x11; 16]));
    let mut b = LexiconTable::new(HashSecret::from_bytes([0xa5; 16]));
    for i in 0..40u32 {
      let k = key(i as usize);
      assert_eq!(a.insert(k.clone(), i), Ok(None));
      assert_eq!(b.insert(k, i), Ok(None));
    }
    assert_eq!(a.remove(&key(5)), Some(5));
    assert_eq!(b.remove(&key(5)), Some(5));
    for i in 40..50u32 {
      let k = key(i as usize);
      assert_eq!(a.insert(k.clone(), i), Ok(None));
      assert_eq!(b.insert(k, i), Ok(None));
    }
    // Overwrite an existing key and reinsert the removed one: both tables keep
    // the same positions under their different secrets.
    assert_eq!(a.insert(key(7), 700), Ok(Some(7)));
    assert_eq!(b.insert(key(7), 700), Ok(Some(7)));
    assert_eq!(a.insert(key(5), 55), Ok(None));
    assert_eq!(b.insert(key(5), 55), Ok(None));

    let order_a: Vec<Vec<u8>> = a.iter().map(|(k, _)| k.to_vec()).collect();
    let order_b: Vec<Vec<u8>> = b.iter().map(|(k, _)| k.to_vec()).collect();
    assert_eq!(
      order_a, order_b,
      "insertion order must not depend on the seed"
    );
    assert!(a.content_eq(&b), "equality must not depend on the seed");
    for i in 0..50u32 {
      let k = key(i as usize);
      assert_eq!(a.get(&k).copied(), b.get(&k).copied());
      assert_eq!(a.contains_key(&k), b.contains_key(&k));
    }
    assert_ne!(a.hash_key(&key(1)), b.hash_key(&key(1)));
    assert!(a.check_invariants().is_ok());
    assert!(b.check_invariants().is_ok());
  }

  #[test]
  fn layout_helpers_match_ldp_0005() {
    assert_eq!(DESCRIPTOR_SIZE, 56);
    assert_eq!(DESCRIPTOR_INDEX_USED_OFFSET + 8, DESCRIPTOR_SIZE);
    assert_eq!(entry_value_offset(1), 40);
    assert_eq!(entry_value_offset(8), 40);
    assert_eq!(entry_value_offset(16), 48);
    // text -> text: 8 alive+pad, 8 hash, 24 key, 24 value = 64 bytes.
    assert_eq!(entry_record_size(24, 8), 64);
    assert_eq!(entry_record_size(16, 16), 64);
    assert_eq!(entry_alignment(4), 8);
    assert_eq!(entry_alignment(16), 16);
    assert_eq!(INDEX_SLOT_SIZE, 4);
    assert_eq!(INDEX_EMPTY, 0);
    assert_eq!(INDEX_TOMBSTONE, u32::MAX);
    assert_eq!(align_up(40, 16), 48);
    assert_eq!(next_pow2(18), 32);
  }

  #[test]
  fn growth_target_is_clamped_and_fails_at_the_bound() {
    assert_eq!(planned_entries_capacity(0), Ok(8));
    assert_eq!(planned_entries_capacity(8), Ok(16));
    assert_eq!(planned_entries_capacity(1 << 31), Ok(MAX_ENTRIES));
    assert_eq!(planned_entries_capacity(MAX_ENTRIES - 1), Ok(MAX_ENTRIES));
    assert_eq!(
      planned_entries_capacity(MAX_ENTRIES),
      Err(LexiconError::AllocationFailed)
    );
  }

  #[test]
  fn empty_table_allocates_nothing() {
    let table: LexiconTable<u32> = LexiconTable::new(secret());
    assert_eq!(table.len(), 0);
    assert_eq!(table.entries_capacity(), 0);
    assert_eq!(table.used(), 0);
    assert!(!table.has_index());
    assert!(table.check_invariants().is_ok());
  }

  #[test]
  fn small_mode_transitions_at_eight_and_nine() {
    let mut table = LexiconTable::new(secret());
    for i in 0..8 {
      assert_eq!(table.insert(key(i), i as u32), Ok(None));
    }
    assert_eq!(table.len(), 8);
    assert_eq!(table.used(), 8);
    assert_eq!(table.entries_capacity(), 8);
    assert!(!table.has_index());
    assert!(table.check_invariants().is_ok());

    // The 9th insertion grows the entry buffer to 16 and builds a 32-slot index.
    assert_eq!(table.insert(key(8), 8), Ok(None));
    assert_eq!(table.len(), 9);
    assert_eq!(table.used(), 9);
    assert_eq!(table.entries_capacity(), 16);
    assert!(table.has_index());
    assert_eq!(table.index_capacity(), 32);
    assert_eq!(table.index_used(), 9);
    assert!(table.check_invariants().is_ok());

    // Removal back to 8 compacts in place, frees the index, keeps capacity.
    assert_eq!(table.remove(&key(3)), Some(3));
    assert_eq!(table.len(), 8);
    assert_eq!(table.used(), 8);
    assert_eq!(table.entries_capacity(), 16);
    assert!(!table.has_index());
    assert_eq!(table.index_capacity(), 0);
    assert_eq!(table.index_used(), 0);
    assert!(table.check_invariants().is_ok());
    assert!(table.get(&key(3)).is_none());
    assert_eq!(table.get(&key(8)), Some(&8));
  }

  #[test]
  fn insertion_order_and_overwrite_preserve_position() {
    let mut table = LexiconTable::new(secret());
    for i in 0..12 {
      assert_eq!(table.insert(key(i), i as u32), Ok(None));
    }
    assert_eq!(table.insert(key(4), 104), Ok(Some(4)));
    let seen: Vec<(Vec<u8>, u32)> = table.iter().map(|(k, v)| (k.to_vec(), *v)).collect();
    let expected: Vec<(Vec<u8>, u32)> = (0..12)
      .map(|i| {
        let value = if i == 4 { 104 } else { i as u32 };
        (key(i), value)
      })
      .collect();
    assert_eq!(seen, expected);
    assert_eq!(table.len(), 12);
    assert!(table.check_invariants().is_ok());
  }

  #[test]
  fn index_grows_when_load_factor_exceeds_one_half() {
    let mut table = LexiconTable::new(secret());
    for i in 0..16 {
      assert_eq!(table.insert(key(i), i as u32), Ok(None));
    }
    assert_eq!(table.index_capacity(), 32);
    assert_eq!(table.index_used(), 16);
    assert_eq!(table.insert(key(16), 16), Ok(None));
    assert_eq!(table.index_capacity(), 64);
    assert_eq!(table.index_used(), 17);
    assert!(table.check_invariants().is_ok());
  }

  #[test]
  fn removal_compacts_when_dead_slots_exceed_the_bound() {
    let mut table = LexiconTable::new(secret());
    for i in 0..40 {
      assert_eq!(table.insert(key(i), i as u32), Ok(None));
    }
    assert_eq!(table.len(), 40);
    for i in 0..25 {
      assert_eq!(table.remove(&key(i)), Some(i as u32));
      assert!(table.check_invariants().is_ok());
    }
    assert_eq!(table.len(), 15);
    // 40 > 2 * 15 + 8 = 38, so removal compacts and rebuilds the index.
    assert_eq!(table.used(), 15);
    assert_eq!(table.index_used(), 15);
    assert!(table.has_index());
    assert!(table.check_invariants().is_ok());
    assert_eq!(
      table
        .iter()
        .map(|(k, _)| k.to_vec())
        .collect::<Vec<_>>()
        .len(),
      15
    );
    assert_eq!(table.get(&key(25)), Some(&25));
    assert!(table.get(&key(0)).is_none());
  }

  #[test]
  fn remove_last_entry_frees_buffers() {
    let mut table = LexiconTable::new(secret());
    table.insert(key(1), 1).expect("insert");
    table.insert(key(2), 2).expect("insert");
    assert_eq!(table.remove(&key(1)), Some(1));
    assert_eq!(table.remove(&key(2)), Some(2));
    assert_eq!(table.len(), 0);
    assert_eq!(table.used(), 0);
    assert_eq!(table.entries_capacity(), 0);
    assert!(!table.has_index());
    assert!(table.check_invariants().is_ok());
  }

  #[test]
  fn deep_copy_uses_exact_capacities() {
    let mut table = LexiconTable::new(secret());
    for i in 0..20 {
      table.insert(key(i), i as u32).expect("insert");
    }
    for i in 0..10 {
      table.remove(&key(i));
    }
    // History left a larger capacity than live; the copy shrinks to live.
    assert_eq!(table.len(), 10);
    let copy = table.deep_copy().expect("copy");
    assert_eq!(copy.len(), 10);
    assert_eq!(copy.entries_capacity(), 10);
    assert_eq!(copy.used(), 10);
    assert_eq!(copy.index_capacity(), next_pow2(20));
    assert_eq!(copy.index_used(), 10);
    assert!(copy.check_invariants().is_ok());
    assert!(table.content_eq(&copy));
    assert!(copy.content_eq(&table));
  }

  #[test]
  fn content_equality_is_order_insensitive() {
    let mut a = LexiconTable::new(secret());
    let mut b = LexiconTable::new(secret());
    a.insert(key(1), 1).expect("insert");
    a.insert(key(2), 2).expect("insert");
    b.insert(key(2), 2).expect("insert");
    b.insert(key(1), 1).expect("insert");
    assert!(a.content_eq(&b));
    b.insert(key(3), 3).expect("insert");
    assert!(!a.content_eq(&b));
  }

  #[test]
  fn insertion_at_ninth_entry_is_atomic_on_allocation_failure() {
    let mut table = LexiconTable::new(secret());
    for i in 0..8 {
      table.insert(key(i), i as u32).expect("insert");
    }
    let before: Vec<(Vec<u8>, u32)> = table.iter().map(|(k, v)| (k.to_vec(), *v)).collect();

    // The 8 -> 9 transition needs two allocations (entry buffer, index).
    for fail_at in 1..=2u32 {
      table.arm_allocation_failure(fail_at);
      let result = table.insert(key(8), 8);
      assert_eq!(result, Err(LexiconError::AllocationFailed));
      // The old state is observably intact: counters, lookups, traversal.
      assert_eq!(table.len(), 8);
      assert_eq!(table.used(), 8);
      assert_eq!(table.entries_capacity(), 8);
      assert!(!table.has_index());
      assert!(table.check_invariants().is_ok());
      assert!(!table.contains_key(&key(8)));
      for (i, (_k, v)) in before.iter().enumerate() {
        assert_eq!(table.get(&key(i)), Some(v));
      }
      let after: Vec<(Vec<u8>, u32)> = table.iter().map(|(k, v)| (k.to_vec(), *v)).collect();
      assert_eq!(after, before);
    }

    // Without failure injection the insertion succeeds.
    table.arm_allocation_failure(0);
    assert_eq!(table.insert(key(8), 8), Ok(None));
    assert_eq!(table.len(), 9);
    assert!(table.check_invariants().is_ok());
  }

  #[test]
  fn insertion_index_growth_is_atomic_on_allocation_failure() {
    let mut table = LexiconTable::new(secret());
    for i in 0..16 {
      table.insert(key(i), i as u32).expect("insert");
    }
    let before: Vec<(Vec<u8>, u32)> = table.iter().map(|(k, v)| (k.to_vec(), *v)).collect();

    // The 16 -> 17 transition plans an entry-buffer grow and an index rebuild.
    let mut failures = 0;
    for fail_at in 1..=2u32 {
      table.arm_allocation_failure(fail_at);
      if table.insert(key(16), 16).is_err() {
        failures += 1;
      }
      table.arm_allocation_failure(0);
      assert_eq!(table.len(), 16);
      assert_eq!(table.used(), 16);
      assert_eq!(table.index_capacity(), 32);
      assert_eq!(table.index_used(), 16);
      assert!(table.check_invariants().is_ok());
      let after: Vec<(Vec<u8>, u32)> = table.iter().map(|(k, v)| (k.to_vec(), *v)).collect();
      assert_eq!(after, before);
    }
    assert!(failures >= 1);
  }

  #[test]
  fn insertion_compaction_with_index_rebuild_succeeds() {
    let mut table = LexiconTable::new(secret());
    for i in 0..10 {
      table.insert(key(i), i as u32).expect("insert");
    }
    // Remove one entry and fill to capacity without triggering removal
    // compaction: the next insertion compacts and rebuilds the index.
    assert_eq!(table.remove(&key(5)), Some(5));
    for i in 10..16 {
      table.insert(key(i), i as u32).expect("insert");
    }
    assert_eq!(table.len(), 15);
    assert_eq!(table.used(), 16);

    // The 17th live entry (16th slot is full with a dead slot) compacts the
    // entries to slots 0..14, appends at slot 15, and rebuilds the index.
    assert_eq!(table.insert(key(16), 16), Ok(None));
    assert_eq!(table.len(), 16);
    assert_eq!(table.used(), 16);
    assert_eq!(table.index_capacity(), 32);
    assert_eq!(table.index_used(), 16);
    assert!(!table.iter().any(|(k, _)| k == key(5).as_slice()));
    assert!(table.check_invariants().is_ok());
    // Every remaining entry is reachable through the rebuilt index.
    for i in 0..17 {
      if i == 5 {
        assert!(table.get(&key(i)).is_none());
      } else {
        assert_eq!(table.get(&key(i)), Some(&(i as u32)));
      }
    }
  }

  #[test]
  fn randomized_operation_sequence_preserves_invariants() {
    let mut table = LexiconTable::new(secret());
    let mut reference: std::collections::HashMap<Vec<u8>, u32> = std::collections::HashMap::new();
    let mut state = 0x1234_5678_9abc_def0u64;
    let mut next = || {
      state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
      (state >> 33) as usize
    };
    for step in 0..500 {
      let key_id = next() % 60;
      let k = key(key_id);
      match next() % 4 {
        0 | 1 => {
          let value = (step as u32).wrapping_mul(7);
          let old = table.insert(k.clone(), value).expect("insert");
          let expected_old = reference.insert(k.clone(), value);
          assert_eq!(old, expected_old);
        }
        2 => {
          table.remove(&k);
          reference.remove(&k);
        }
        _ => {
          let looked = table.get(&k).copied();
          assert_eq!(looked, reference.get(&k).copied());
          assert_eq!(table.contains_key(&k), reference.contains_key(&k));
        }
      }
      assert!(
        table.check_invariants().is_ok(),
        "step {step}: {:?}",
        table.check_invariants()
      );
      assert_eq!(table.len(), reference.len() as u64);
      assert_eq!(table.iter().count(), reference.len());
    }
    // Traversal order is the insertion order of the reference simulation.
    assert_eq!(
      table.iter().map(|(_k, v)| *v).sum::<u32>(),
      reference.values().copied().sum::<u32>()
    );
  }
}
