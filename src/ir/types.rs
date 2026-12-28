//! IR Type System
//!
//! Defines the type system for the Lale IR. These types map directly from
//! Lale's source-level types and are used throughout the IR.

use std::fmt;

/// IR types representing all possible value types in the IR.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IrType {
  /// No value (for void functions)
  Void,
  /// Boolean (1 bit logical)
  Bool,
  /// Signed 8-bit integer
  I8,
  /// Signed 16-bit integer
  I16,
  /// Signed 32-bit integer
  I32,
  /// Signed 64-bit integer
  I64,
  /// Unsigned 8-bit integer
  U8,
  /// Unsigned 16-bit integer
  U16,
  /// Unsigned 32-bit integer
  U32,
  /// Unsigned 64-bit integer
  U64,
  /// Raw byte (8-bit octet). Unlike `u8`, this is not a number: it has no
  /// arithmetic or ordering operators, only bitwise operations and explicit
  /// conversions to/from integer types.
  Byte,
  /// 16-bit floating point (IEEE 754 half)
  F16,
  /// 32-bit floating point (IEEE 754 single)
  F32,
  /// 64-bit floating point (IEEE 754 double)
  F64,
  /// Unicode character (32-bit codepoint)
  Char,
  /// Typed pointer (platform-sized) pointing to a value of the specified type.
  /// Use `IrType::ptr(ty)` to create, or `IrType::raw_ptr()` for opaque pointers.
  Ptr(Box<IrType>),
  /// Typed function pointer (T-023): a code pointer carrying the signature it
  /// may be called through. Pointer-sized, but not a data pointer: it does not
  /// unify with `Ptr`, and `value at` will not dereference it.
  Fn {
    params: Vec<IrType>,
    ret: Box<IrType>,
  },
  /// Fixed-size array
  Array { element: Box<IrType>, size: u64 },
  /// Dynamic (runtime-sized) array descriptor (LDP-0003 §4.2.4 / §4.2.6). Rank 1
  /// is the 32-byte `{ ptr, rank, count, capacity }` descriptor; rank `r > 1` is
  /// `{ ptr, rank, count_1 … count_r }` with no capacity. The element payload
  /// lives in a separate buffer owned by the descriptor.
  DynamicArray { element: Box<IrType>, rank: u64 },
  /// Built-in lexicon descriptor (LDP-0005 §3.7): the 56-byte insertion-ordered
  /// map descriptor on 64-bit hosts. The key type is explicit for future
  /// non-text keys; 1.0.0 semantic analysis restricts it to `text`. The value
  /// type is any non-reference type.
  Lexicon {
    key: Box<IrType>,
    value: Box<IrType>,
  },
  /// User-defined struct (type)
  Struct { name: String },
  /// Optional type (T?)
  Optional(Box<IrType>),
  /// Non-owning reference value (LDP-0003 §3.1.4, LDP-0013 §3.1.4): an 8-byte
  /// pointer. The encoding is always 8 bytes, but the pointer designates one of
  /// two things depending on the target:
  ///
  /// - A **count-carrying** target (`DynamicArray`, `text`, `binary`) points at
  ///   a materialised descriptor copy: count/length words stay stable while the
  ///   payload bytes are shared with the origin.
  /// - A **storage** target (scalars, `pointer`, structs, enums, optionals,
  ///   lexicons) points at the origin's storage slot, so reads and writes go
  ///   through the origin.
  ///
  /// A reference owns nothing, so a destructor is a no-op and a shallow copy is
  /// the whole copy.
  Reference { target: Box<IrType> },
}

/// Size in bytes of a dynamic-array descriptor for the given rank (LDP-0003
/// §4.2.4). Rank 1 is `{ ptr, rank, count, capacity }` (4 words, 32 bytes); rank
/// `r > 1` is `{ ptr, rank, count_1 … count_r }` (`2 + r` words, no capacity).
/// Returns `None` for rank 0 or a descriptor whose byte size does not fit `u32`.
pub fn dynamic_array_descriptor_size(rank: u64) -> Option<u32> {
  if rank == 0 {
    return None;
  }
  let words = if rank == 1 { 4 } else { 2 + rank };
  let bytes = 8u64.checked_mul(words)?;
  if bytes > u32::MAX as u64 {
    return None;
  }
  Some(bytes as u32)
}

/// Name of the helper struct that carries an optional value `T?`.
///
/// The IR prints a struct name verbatim after `%`, so the name may not contain
/// the tokenizer's punctuation. A composite inner type would otherwise leak its
/// spelling into the name — a descriptor such as `2D array<f64>` would produce
/// `%optional_2D array<f64>`, which broke struct-definition parsing and
/// therefore `--roundtrip`. The inner type is rendered, its `%` prefixes are
/// dropped (so `%Pair` stays `Pair`), and the result goes through the shared
/// name sanitiser.
///
/// The definition (`ensure_optional_struct` in IR generation), the layout lookup
/// (`optional_payload_offset` in the interpreter), and
/// `is_optional_struct_type` all derive the name from this one function, so they
/// cannot disagree. The `optional_` prefix is part of that contract.
pub fn optional_struct_name(inner: &IrType) -> String {
  let rendered = inner.to_string().replace('%', "");
  format!(
    "optional_{}",
    crate::semantic_analysis::QualifiedFunctionName::sanitize_type_component(&rendered)
  )
}

/// One field of a dynamic-array descriptor (LDP-0003 §4.2.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescriptorField {
  /// Field name as written in the ABI: `ptr`, `rank`, `count`, `capacity`,
  /// or `count_<i>` for a rectangular descriptor.
  pub name: String,
  /// Byte offset from the start of the descriptor.
  pub offset: u64,
  /// Field width in bytes.
  pub size: u64,
}

/// The ABI layout of a dynamic-array descriptor, field by field.
///
/// Every descriptor field is one 8-byte word, so a descriptor is 8-byte aligned
/// whatever its rank, and the field table always agrees with
/// [`dynamic_array_descriptor_size`]. Rank 1 carries `capacity`; a rectangular
/// descriptor carries one `count_<i>` per dimension and no capacity, because a
/// rectangular array is always compact (LDP-0003 §4.2.4).
///
/// Returns `None` for rank 0.
pub fn dynamic_array_descriptor_fields(rank: u64) -> Option<Vec<DescriptorField>> {
  // Reject a rank whose descriptor size cannot be represented, so callers see
  // one answer for "this rank is unusable" from both helpers.
  dynamic_array_descriptor_size(rank)?;

  let mut fields = vec![
    DescriptorField {
      name: "ptr".to_string(),
      offset: 0,
      size: 8,
    },
    DescriptorField {
      name: "rank".to_string(),
      offset: 8,
      size: 8,
    },
  ];

  if rank == 1 {
    fields.push(DescriptorField {
      name: "count".to_string(),
      offset: 16,
      size: 8,
    });
    fields.push(DescriptorField {
      name: "capacity".to_string(),
      offset: 24,
      size: 8,
    });
  } else {
    for dimension in 1..=rank {
      fields.push(DescriptorField {
        name: format!("count_{dimension}"),
        offset: 8 + 8 * dimension,
        size: 8,
      });
    }
  }

  Some(fields)
}

impl IrType {
  /// Returns true if this is a signed integer type.
  pub fn is_signed_int(&self) -> bool {
    matches!(self, IrType::I8 | IrType::I16 | IrType::I32 | IrType::I64)
  }

  /// Returns true if this is an unsigned integer type.
  pub fn is_unsigned_int(&self) -> bool {
    matches!(self, IrType::U8 | IrType::U16 | IrType::U32 | IrType::U64)
  }

  /// Returns true if this is the raw `byte` type (an octet, not a number).
  pub fn is_byte(&self) -> bool {
    matches!(self, IrType::Byte)
  }

  /// Returns true if this is any integer type.
  pub fn is_integer(&self) -> bool {
    self.is_signed_int() || self.is_unsigned_int()
  }

  /// Returns true if this is a floating-point type.
  pub fn is_float(&self) -> bool {
    matches!(self, IrType::F16 | IrType::F32 | IrType::F64)
  }

  /// Returns true if this is a numeric type (integer or float).
  pub fn is_numeric(&self) -> bool {
    self.is_integer() || self.is_float()
  }

  /// Returns true if this is a pointer type.
  pub fn is_ptr(&self) -> bool {
    matches!(self, IrType::Ptr(_))
  }

  /// Returns true if this is a typed function pointer type.
  pub fn is_fn(&self) -> bool {
    matches!(self, IrType::Fn { .. })
  }

  /// Returns the pointee type if this is a pointer, None otherwise.
  pub fn pointee(&self) -> Option<&IrType> {
    match self {
      IrType::Ptr(inner) => Some(inner),
      _ => None,
    }
  }

  /// Returns the size in bits for primitive types.
  pub fn bit_size(&self) -> Option<u32> {
    match self {
      IrType::Bool => Some(1),
      IrType::I8 | IrType::U8 | IrType::Byte => Some(8),
      IrType::I16 | IrType::U16 | IrType::F16 => Some(16),
      IrType::I32 | IrType::U32 | IrType::F32 | IrType::Char => Some(32),
      IrType::I64 | IrType::U64 | IrType::F64 | IrType::Ptr(_) => Some(64),
      IrType::Fn { .. } => Some(64),
      IrType::Reference { .. } => Some(64),
      IrType::Void => Some(0),
      IrType::Array { .. }
      | IrType::DynamicArray { .. }
      | IrType::Lexicon { .. }
      | IrType::Struct { .. }
      | IrType::Optional(_) => None,
    }
  }

  /// Returns the size in bytes, or `None` if the size cannot be determined
  /// without external context (e.g., struct layouts).
  pub fn size_bytes(&self) -> Option<u32> {
    match self {
      IrType::Void => Some(0),
      IrType::Bool => Some(1),
      IrType::I8 | IrType::U8 | IrType::Byte => Some(1),
      IrType::I16 | IrType::U16 | IrType::F16 => Some(2),
      IrType::I32 | IrType::U32 | IrType::F32 | IrType::Char => Some(4),
      IrType::I64 | IrType::U64 | IrType::F64 | IrType::Ptr(_) => Some(8),
      IrType::Fn { .. } => Some(8),
      IrType::Reference { .. } => Some(8),
      IrType::Array { element, size } => element.size_bytes().map(|s| s * (*size as u32)),
      IrType::DynamicArray { rank, .. } => dynamic_array_descriptor_size(*rank),
      IrType::Lexicon { .. } => Some(56),
      IrType::Struct { .. } => None, // requires struct layout from Module
      IrType::Optional(inner) => {
        // 1 byte discriminant + inner type size
        inner.size_bytes().map(|s| 1 + s)
      }
    }
  }

  /// Create a typed pointer to the given type.
  pub fn ptr(pointee: IrType) -> Self {
    IrType::Ptr(Box::new(pointee))
  }

  /// Create a typed function pointer type (T-023).
  pub fn fn_type(params: Vec<IrType>, ret: IrType) -> Self {
    IrType::Fn {
      params,
      ret: Box::new(ret),
    }
  }

  /// Create a raw/opaque pointer (pointer to Void).
  /// Use this when the pointee type is unknown or irrelevant.
  pub fn raw_ptr() -> Self {
    IrType::Ptr(Box::new(IrType::Void))
  }

  /// Create an array type.
  pub fn array(element: IrType, size: u64) -> Self {
    IrType::Array {
      element: Box::new(element),
      size,
    }
  }

  /// Create a dynamic (runtime-sized) array descriptor type (LDP-0003).
  pub fn dynamic_array(element: IrType, rank: u64) -> Self {
    IrType::DynamicArray {
      element: Box::new(element),
      rank,
    }
  }

  /// Create a built-in lexicon descriptor type (LDP-0005 §3.7).
  pub fn lexicon(key: IrType, value: IrType) -> Self {
    IrType::Lexicon {
      key: Box::new(key),
      value: Box::new(value),
    }
  }

  /// A lexicon with the 1.0.0 `text` key type.
  pub fn text_lexicon(value: IrType) -> Self {
    Self::lexicon(IrType::struct_ref("text"), value)
  }

  /// Create a struct type reference.
  pub fn struct_ref(name: impl Into<String>) -> Self {
    IrType::Struct { name: name.into() }
  }

  /// Create an optional type wrapping the given inner type.
  pub fn optional(inner: IrType) -> Self {
    IrType::Optional(Box::new(inner))
  }

  /// Create a non-owning reference to the given target type.
  pub fn reference(target: IrType) -> Self {
    IrType::Reference {
      target: Box::new(target),
    }
  }

  /// The dynamic-array element and rank a value of this type reads as.
  ///
  /// A reference to a dynamic array reads through to its target: the reference
  /// value is an 8-byte pointer to a descriptor copy whose payload is shared
  /// with the origin (LDP-0003 §3.1.4).
  pub fn dynamic_array_element_and_rank(&self) -> Option<(&IrType, u64)> {
    match self {
      IrType::DynamicArray { element, rank } => Some((element, *rank)),
      IrType::Reference { target } => match target.as_ref() {
        IrType::DynamicArray { element, rank } => Some((element, *rank)),
        _ => None,
      },
      _ => None,
    }
  }
}

impl fmt::Display for IrType {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      IrType::Void => write!(f, "void"),
      IrType::Bool => write!(f, "bool"),
      IrType::I8 => write!(f, "i8"),
      IrType::I16 => write!(f, "i16"),
      IrType::I32 => write!(f, "i32"),
      IrType::I64 => write!(f, "i64"),
      IrType::U8 => write!(f, "u8"),
      IrType::U16 => write!(f, "u16"),
      IrType::U32 => write!(f, "u32"),
      IrType::U64 => write!(f, "u64"),
      IrType::Byte => write!(f, "byte"),
      IrType::F16 => write!(f, "f16"),
      IrType::F32 => write!(f, "f32"),
      IrType::F64 => write!(f, "f64"),
      IrType::Char => write!(f, "char"),
      IrType::Ptr(pointee) => {
        if **pointee == IrType::Void {
          write!(f, "ptr")
        } else {
          write!(f, "ptr<{}>", pointee)
        }
      }
      IrType::Fn { params, ret } => {
        let params_str = params
          .iter()
          .map(|param| param.to_string())
          .collect::<Vec<_>>()
          .join(", ");
        write!(f, "fn<{params_str}> returns {ret}")
      }
      IrType::Array { element, size } => write!(f, "[{} x {}]", size, element),
      IrType::DynamicArray { element, rank } => {
        if *rank <= 1 {
          write!(f, "array<{}>", element)
        } else {
          write!(f, "{rank}D array<{}>", element)
        }
      }
      IrType::Lexicon { key, value } => write!(f, "lexicon<{}, {}>", key, value),
      IrType::Struct { name } => write!(f, "%{}", name),
      IrType::Optional(inner) => write!(f, "{}?", inner),
      IrType::Reference { target } => write!(f, "ref<{}>", target),
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  /// The descriptor field table is the ABI contract (LDP-0003 §4.2.4): rank 1
  /// carries `capacity`, a rectangular rank carries one `count_<i>` per
  /// dimension and no capacity, and every field is one 8-byte word.
  #[test]
  fn descriptor_fields_match_the_abi_table() {
    let rank_one = dynamic_array_descriptor_fields(1).expect("rank 1 has a layout");
    assert_eq!(
      rank_one
        .iter()
        .map(|field| (field.name.as_str(), field.offset, field.size))
        .collect::<Vec<_>>(),
      vec![
        ("ptr", 0, 8),
        ("rank", 8, 8),
        ("count", 16, 8),
        ("capacity", 24, 8),
      ]
    );

    let rank_two = dynamic_array_descriptor_fields(2).expect("rank 2 has a layout");
    assert_eq!(
      rank_two
        .iter()
        .map(|field| (field.name.as_str(), field.offset))
        .collect::<Vec<_>>(),
      vec![("ptr", 0), ("rank", 8), ("count_1", 16), ("count_2", 24)]
    );
    assert!(
      rank_two.iter().all(|field| field.name != "capacity"),
      "a rectangular descriptor has no capacity"
    );
  }

  /// Every rank's field table must tile the descriptor exactly: no gaps, no
  /// overlaps, and the same total size the size helper reports.
  #[test]
  fn descriptor_fields_tile_the_descriptor() {
    for rank in 1..=16 {
      let fields = dynamic_array_descriptor_fields(rank).expect("layout");
      let mut expected_offset = 0u64;
      for field in &fields {
        assert_eq!(field.offset, expected_offset, "rank {rank} field table");
        assert_eq!(field.size, 8, "rank {rank} fields are one word each");
        expected_offset += field.size;
      }
      assert_eq!(
        expected_offset,
        dynamic_array_descriptor_size(rank).expect("size") as u64,
        "rank {rank} size must agree with the field table"
      );
    }
  }

  #[test]
  fn descriptor_fields_reject_rank_zero() {
    assert!(dynamic_array_descriptor_fields(0).is_none());
  }

  #[test]
  fn test_integer_classification() {
    assert!(IrType::I32.is_signed_int());
    assert!(IrType::U32.is_unsigned_int());
    assert!(IrType::I64.is_integer());
    assert!(!IrType::F64.is_integer());
  }

  #[test]
  fn test_float_classification() {
    assert!(IrType::F32.is_float());
    assert!(IrType::F64.is_float());
    assert!(!IrType::I32.is_float());
  }

  #[test]
  fn test_bit_sizes() {
    assert_eq!(IrType::I8.bit_size(), Some(8));
    assert_eq!(IrType::I32.bit_size(), Some(32));
    assert_eq!(IrType::F64.bit_size(), Some(64));
    assert_eq!(IrType::raw_ptr().bit_size(), Some(64));
    assert_eq!(IrType::ptr(IrType::I32).bit_size(), Some(64));
  }

  #[test]
  fn test_display() {
    assert_eq!(format!("{}", IrType::I32), "i32");
    assert_eq!(format!("{}", IrType::array(IrType::I32, 10)), "[10 x i32]");
    assert_eq!(format!("{}", IrType::struct_ref("Point")), "%Point");
    assert_eq!(format!("{}", IrType::optional(IrType::I32)), "i32?");
    assert_eq!(format!("{}", IrType::optional(IrType::F64)), "f64?");
  }

  #[test]
  fn test_dynamic_array_display() {
    assert_eq!(
      format!("{}", IrType::dynamic_array(IrType::I32, 1)),
      "array<i32>"
    );
    assert_eq!(
      format!("{}", IrType::dynamic_array(IrType::I32, 2)),
      "2D array<i32>"
    );
    assert_eq!(
      format!("{}", IrType::dynamic_array(IrType::F64, 3)),
      "3D array<f64>"
    );
  }

  /// The optional helper-struct name is embedded in printed IR, so it must not
  /// contain characters the IR tokenizer treats as punctuation. `2D array<f64>?`
  /// would otherwise print as `%optional_2D array<f64>?`, which cannot be
  /// re-read as a struct name.
  #[test]
  fn optional_struct_name_is_ir_safe() {
    let name = optional_struct_name(&IrType::dynamic_array(IrType::F64, 2));
    assert_eq!(name, "optional_2D_array_f64_");
    for forbidden in [
      '<', '>', '?', ' ', '=', ':', ',', '(', ')', '{', '}', '[', ']', ';', '"', '%',
    ] {
      assert!(
        !name.contains(forbidden),
        "optional struct name '{name}' must not contain '{forbidden}'"
      );
    }
    // The `optional_` prefix is how `is_optional_struct_type` recognises the
    // struct, so it must survive sanitising.
    assert!(name.starts_with("optional_"));
    // Distinct inner types must not collide after sanitising.
    assert_ne!(
      name,
      optional_struct_name(&IrType::dynamic_array(IrType::I32, 1))
    );
    assert_ne!(name, optional_struct_name(&IrType::I32));
  }

  #[test]
  fn test_dynamic_array_descriptor_size() {
    // Rank 1: { ptr, rank, count, capacity } = 4 words = 32 bytes.
    assert_eq!(dynamic_array_descriptor_size(1), Some(32));
    // Rank 2: { ptr, rank, count_1, count_2 } = 4 words = 32 bytes.
    assert_eq!(dynamic_array_descriptor_size(2), Some(32));
    // Rank 3: { ptr, rank, count_1..count_3 } = 5 words = 40 bytes.
    assert_eq!(dynamic_array_descriptor_size(3), Some(40));
    assert_eq!(IrType::dynamic_array(IrType::I32, 1).size_bytes(), Some(32));
    assert_eq!(IrType::dynamic_array(IrType::F64, 3).size_bytes(), Some(40));
    // The descriptor size is independent of the element type.
    assert_eq!(
      IrType::dynamic_array(IrType::Byte, 1).size_bytes(),
      Some(32)
    );
  }

  #[test]
  fn test_typed_pointers() {
    // Raw pointer (opaque)
    let raw = IrType::raw_ptr();
    assert!(raw.is_ptr());
    assert_eq!(raw.pointee(), Some(&IrType::Void));
    assert_eq!(format!("{}", raw), "ptr");

    // Typed pointer to i32
    let ptr_i32 = IrType::ptr(IrType::I32);
    assert!(ptr_i32.is_ptr());
    assert_eq!(ptr_i32.pointee(), Some(&IrType::I32));
    assert_eq!(format!("{}", ptr_i32), "ptr<i32>");

    // Pointer to text struct
    let ptr_text = IrType::ptr(IrType::struct_ref("text"));
    assert!(ptr_text.is_ptr());
    assert_eq!(ptr_text.pointee(), Some(&IrType::struct_ref("text")));
    assert_eq!(format!("{}", ptr_text), "ptr<%text>");

    // Pointer to struct
    let ptr_textuct = IrType::ptr(IrType::struct_ref("Person"));
    assert!(ptr_textuct.is_ptr());
    assert_eq!(format!("{}", ptr_textuct), "ptr<%Person>");

    // Nested pointer (pointer to pointer)
    let ptr_ptr = IrType::ptr(IrType::ptr(IrType::I32));
    assert_eq!(format!("{}", ptr_ptr), "ptr<ptr<i32>>");
  }
}
