//! The FFI return contract of an imported function (LDP-0003 §3.3.2, §4.2.5).
//!
//! A foreign function declared to return an array, `text`, or `binary` hands back
//! a bare pointer. The declaration states how the compiler must turn that
//! pointer into a Lale value — `ref` / `readonly ref` (non-owning) or `copy`
//! (Lale-owned deep copy) — and binds the result's count to one of the declared
//! parameters. The contract lives on the [`ExternFunc`](crate::ir::ExternFunc)
//! itself because that is what code generation consults at every call site and
//! what IR serialisation must preserve.
//!
//! The foreign symbol still returns a plain `pointer`; the descriptor is built
//! in Lale code after the call, which is why the boundary needs no marshalling
//! layer (§4.2.5).

/// How the foreign pointer becomes a Lale value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FfiReturnMode {
  /// `ref of T` / `readonly ref of T`: a non-owning reference. Lale never frees
  /// the buffer; the program releases it with the library's own deallocator.
  Ref { readonly: bool },
  /// `copy T`: the foreign side keeps the original, so Lale deep-copies into
  /// storage it owns.
  Copy,
}

/// What the returned pointer addresses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FfiReturnShape {
  /// An array whose per-dimension extents are the call arguments at these
  /// 0-based parameter indices, outermost first.
  Array { rank: u64, extents: Vec<u32> },
  /// A `text` whose code-point count is the argument at this index.
  Text { chars: u32 },
  /// A `binary` whose byte count is the argument at this index.
  Binary { bytes: u32 },
}

/// A resolved FFI return contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FfiReturnSpec {
  pub mode: FfiReturnMode,
  pub shape: FfiReturnShape,
}

impl FfiReturnSpec {
  /// The number of extent parameters the declaration binds: one per array
  /// dimension, or one for `text` / `binary`.
  pub fn extent_count(&self) -> usize {
    match &self.shape {
      FfiReturnShape::Array { extents, .. } => extents.len(),
      FfiReturnShape::Text { .. } | FfiReturnShape::Binary { .. } => 1,
    }
  }

  /// True when the declaration names `copy` ownership.
  pub fn is_copy(&self) -> bool {
    self.mode == FfiReturnMode::Copy
  }

  /// True when `readonly` qualifies the reference.
  pub fn is_readonly(&self) -> bool {
    matches!(self.mode, FfiReturnMode::Ref { readonly: true })
  }

  /// True for a rank-1 array result, the only shape whose zero-count reference
  /// preserves the origin pointer verbatim (LDP-0003 §2.1.3, §4.2.4).
  pub fn is_rank_one_array(&self) -> bool {
    matches!(&self.shape, FfiReturnShape::Array { rank: 1, .. })
  }

  /// True for a rectangular array result, whose zero-product shape must have a
  /// null pointer (§4.2.5).
  pub fn is_rectangular(&self) -> bool {
    matches!(&self.shape, FfiReturnShape::Array { rank, .. } if *rank > 1)
  }

  /// The textual form printed after the extern's return type, e.g.
  /// `copy array 1 0` or `readonly ref text 1`.
  pub fn render(&self) -> String {
    let mode = match self.mode {
      FfiReturnMode::Ref { readonly: false } => "ref".to_string(),
      FfiReturnMode::Ref { readonly: true } => "readonly ref".to_string(),
      FfiReturnMode::Copy => "copy".to_string(),
    };
    let shape = match &self.shape {
      FfiReturnShape::Array { rank, extents } => {
        let indices: Vec<String> = extents.iter().map(|index| index.to_string()).collect();
        format!("array {rank} {}", indices.join(" "))
      }
      FfiReturnShape::Text { chars } => format!("text {chars}"),
      FfiReturnShape::Binary { bytes } => format!("binary {bytes}"),
    };
    format!("{mode} {shape}")
  }

  /// Parse the textual form produced by [`Self::render`].
  pub fn parse(text: &str) -> Result<Self, String> {
    let mut words = text.split_whitespace();
    let mode = match words.next() {
      Some("copy") => FfiReturnMode::Copy,
      Some("ref") => FfiReturnMode::Ref { readonly: false },
      Some("readonly") => match words.next() {
        Some("ref") => FfiReturnMode::Ref { readonly: true },
        other => {
          return Err(format!(
            "expected `ref` after `readonly` in an FFI return contract, found {other:?}"
          ));
        }
      },
      other => {
        return Err(format!(
          "expected an FFI return mode (`ref`, `readonly ref`, `copy`), found {other:?}"
        ));
      }
    };
    let parse_index =
      |words: &mut std::str::SplitWhitespace<'_>, what: &str| -> Result<u32, String> {
        match words.next() {
          Some(word) => word.parse::<u32>().map_err(|_| {
            format!("invalid {what} parameter index '{word}' in an FFI return contract")
          }),
          None => Err(format!(
            "missing {what} parameter index in an FFI return contract"
          )),
        }
      };
    let shape = match words.next() {
      Some("array") => {
        let rank = match words.next() {
          Some(word) => word
            .parse::<u64>()
            .map_err(|_| format!("invalid array rank '{word}' in an FFI return contract"))?,
          None => return Err("missing array rank in an FFI return contract".to_string()),
        };
        let mut extents = Vec::with_capacity(rank as usize);
        for _ in 0..rank {
          extents.push(parse_index(&mut words, "extent")?);
        }
        FfiReturnShape::Array { rank, extents }
      }
      Some("text") => FfiReturnShape::Text {
        chars: parse_index(&mut words, "chars")?,
      },
      Some("binary") => FfiReturnShape::Binary {
        bytes: parse_index(&mut words, "bytes")?,
      },
      other => {
        return Err(format!(
          "expected an FFI return shape (`array`, `text`, `binary`), found {other:?}"
        ));
      }
    };
    if words.next().is_some() {
      return Err(format!(
        "trailing words in an FFI return contract: '{text}'"
      ));
    }
    Ok(FfiReturnSpec { mode, shape })
  }
}
