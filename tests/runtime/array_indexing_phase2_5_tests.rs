//! Type-string to IR-type conversion and row-major stride arithmetic.
//!
//! Array types reach the IR through the dynamic spellings (`array of T` /
//! `ND array of T`); the legacy bracketed source spellings were removed with
//! LDP-0003 Phase 3d. The stride tests below are the row-major arithmetic the
//! rectangular indexing path shares, expressed over plain extent lists.

#[cfg(test)]
mod array_indexing_phase_2_5_tests {
  use lale::ir::types::IrType;
  use lale::ir_gen::IrGenerator;

  #[test]
  fn test_extract_base_type_simple() {
    let ir = IrGenerator::new("test");
    assert_eq!(ir.extract_base_type_pub("i32"), "i32");
    assert_eq!(ir.extract_base_type_pub("f64"), "f64");
    assert_eq!(ir.extract_base_type_pub("u8"), "u8");
  }

  #[test]
  fn test_extract_base_type_leaves_dynamic_spelling_intact() {
    // An array's extent is not part of the type, so the whole spelling is the
    // base for the scalar-size helper.
    let ir = IrGenerator::new("test");
    assert_eq!(ir.extract_base_type_pub("array of i32"), "array of i32");
    assert_eq!(
      ir.extract_base_type_pub("2D array of f64"),
      "2D array of f64"
    );
  }

  #[test]
  fn test_type_string_to_ir_type_integers() {
    let ir = IrGenerator::new("test");
    // Test integer types
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("u8")),
      format!("{:?}", IrType::U8)
    );
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("i32")),
      format!("{:?}", IrType::I32)
    );
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("u64")),
      format!("{:?}", IrType::U64)
    );
  }

  #[test]
  fn test_type_string_to_ir_type_floats() {
    let ir = IrGenerator::new("test");
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("f32")),
      format!("{:?}", IrType::F32)
    );
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("f64")),
      format!("{:?}", IrType::F64)
    );
  }

  #[test]
  fn test_type_string_to_ir_type_special() {
    let ir = IrGenerator::new("test");
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("bool")),
      format!("{:?}", IrType::Bool)
    );
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("char")),
      format!("{:?}", IrType::U32)
    );
  }

  #[test]
  fn test_type_string_to_ir_type_dynamic_arrays() {
    let ir = IrGenerator::new("test");
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("array of i32")),
      format!("{:?}", IrType::dynamic_array(IrType::I32, 1))
    );
    assert_eq!(
      format!("{:?}", ir.type_string_to_ir_type_pub("2D array of f64")),
      format!("{:?}", IrType::dynamic_array(IrType::F64, 2))
    );
    assert_eq!(
      format!(
        "{:?}",
        ir.type_string_to_ir_type_pub("array of array of i32")
      ),
      format!(
        "{:?}",
        IrType::dynamic_array(IrType::dynamic_array(IrType::I32, 1), 1)
      )
    );
  }

  // Test stride computation for multi-dimensional arrays.
  // For a 3 x 4 rectangular block:
  // - arr[1][1] is at element offset 0
  // - arr[1][2] is at element offset 1
  // - arr[2][1] is at element offset 4
  // - arr[2][2] is at element offset 5
  #[test]
  fn test_multidimensional_stride_2d() {
    // Stride for first dimension of [3, 4] should be 4
    // Stride for second dimension should be 1
    let dims = [3i64, 4i64];

    // For dimension 0, stride = product of dims[1..] = 4
    let stride_dim0 = {
      let mut s = 1i64;
      for dim in &dims[1..] {
        s *= dim;
      }
      s
    };
    assert_eq!(stride_dim0, 4);

    // For dimension 1, stride = product of dims[2..] = 1
    let stride_dim1 = {
      let mut s = 1i64;
      for dim in &dims[2..] {
        s *= dim;
      }
      s
    };
    assert_eq!(stride_dim1, 1);
  }

  #[test]
  fn test_multidimensional_stride_3d() {
    // Stride for [3, 4, 5]
    let dims = [3i64, 4i64, 5i64];

    // Dimension 0: stride = 4 * 5 = 20
    let stride_dim0 = {
      let mut s = 1i64;
      for dim in &dims[1..] {
        s *= dim;
      }
      s
    };
    assert_eq!(stride_dim0, 20);

    // Dimension 1: stride = 5
    let stride_dim1 = {
      let mut s = 1i64;
      for dim in &dims[2..] {
        s *= dim;
      }
      s
    };
    assert_eq!(stride_dim1, 5);

    // Dimension 2: stride = 1
    let stride_dim2 = {
      let mut s = 1i64;
      for dim in &dims[3..] {
        s *= dim;
      }
      s
    };
    assert_eq!(stride_dim2, 1);
  }
}
