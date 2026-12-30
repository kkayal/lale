//! Locale-independent value formatting for LDP-0014.
//!
//! The compiler lowers every format clause to runtime calls into this module
//! (through the interpreter's `__lale_format_*` hooks). Keeping the numeric and
//! layout rules here, as pure Rust, makes the contract easy to test and gives a
//! future AOT backend one specification to mirror.
//!
//! Numeric rounding uses the exact binary value of an `f64`: finite values are
//! decomposed into `m × 2^e`, expanded to their exact decimal digits with a
//! small big-integer helper, and then rounded half-to-even at the requested
//! decimal position. No intermediate shortest-decimal string is rounded.

/// Packed-flag layout shared with IR generation.
///
/// Bits 0..=2: format kind (0 default, 1 decimal, 2 hexadecimal, 3 octal,
/// 4 binary, 5 scientific). Bits 3..=4: alignment (0 default, 1 left, 2 right,
/// 3 center). Bit 5: `padding zeros`. Bits 6..=7: sign mode (0 none, 1 plus,
/// 2 space). Bit 8: `places` present. Bit 9: `significant` present. Bit 10:
/// `limit` present. Bit 11: `group` present. Bit 12: `summary`.
pub const KIND_MASK: u32 = 0b111;
pub const KIND_SHIFT: u32 = 0;
pub const ALIGN_SHIFT: u32 = 3;
pub const ALIGN_MASK: u32 = 0b11;
pub const PADDING_ZEROS_BIT: u32 = 1 << 5;
pub const SIGN_SHIFT: u32 = 6;
pub const SIGN_MASK: u32 = 0b11;
pub const HAS_PLACES_BIT: u32 = 1 << 8;
pub const HAS_SIGNIFICANT_BIT: u32 = 1 << 9;
pub const HAS_LIMIT_BIT: u32 = 1 << 10;
pub const HAS_GROUP_BIT: u32 = 1 << 11;
pub const SUMMARY_BIT: u32 = 1 << 12;
/// Internal flag set only while laying out a `summary` placeholder label. The
/// placeholder follows binary's right alignment, while ordinary text fields in
/// the same composite keep text's left alignment.
pub const PLACEHOLDER_ALIGN_BIT: u32 = 1 << 13;

/// Upper bound on generated formatting work (in characters/digits). Requests
/// beyond this fail as a normal runtime error instead of exhausting memory.
const MAX_OUTPUT_CHARS: u64 = 16 * 1024 * 1024;

/// Representation kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatKind {
  Default,
  Decimal,
  Hexadecimal,
  Octal,
  Binary,
  Scientific,
}

/// Width/alignment mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
  Left,
  Right,
  Center,
}

/// Sign mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignMode {
  None,
  Plus,
  Space,
}

/// Parsed runtime formatting options.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormatOptions {
  pub kind: FormatKind,
  pub align: Option<Alignment>,
  pub padding_zeros: bool,
  pub sign: SignMode,
  pub width: Option<u32>,
  pub places: Option<u32>,
  pub significant: Option<u32>,
  pub limit: Option<u32>,
  pub group: Option<u32>,
  pub summary: bool,
  pub placeholder_align: bool,
}

impl Default for FormatOptions {
  fn default() -> Self {
    Self {
      kind: FormatKind::Default,
      align: None,
      padding_zeros: false,
      sign: SignMode::None,
      width: None,
      places: None,
      significant: None,
      limit: None,
      group: None,
      summary: false,
      placeholder_align: false,
    }
  }
}

impl FormatOptions {
  /// Decode the packed flags and the five parameter words.
  ///
  /// Reserved or malformed bit patterns are an internal ABI error; failing here
  /// prevents a corrupt spec from silently changing the requested format.
  pub fn from_packed(
    flags: u32,
    width: u32,
    places: u32,
    significant: u32,
    limit: u32,
    group: u32,
  ) -> Result<Self, String> {
    let kind_code = (flags >> KIND_SHIFT) & KIND_MASK;
    let kind = match kind_code {
      0 => FormatKind::Default,
      1 => FormatKind::Decimal,
      2 => FormatKind::Hexadecimal,
      3 => FormatKind::Octal,
      4 => FormatKind::Binary,
      5 => FormatKind::Scientific,
      other => return Err(format!("invalid packed format kind {other}")),
    };
    let align = match (flags >> ALIGN_SHIFT) & ALIGN_MASK {
      0 => None,
      1 => Some(Alignment::Left),
      2 => Some(Alignment::Right),
      3 => Some(Alignment::Center),
      other => return Err(format!("invalid packed alignment {other}")),
    };
    let sign = match (flags >> SIGN_SHIFT) & SIGN_MASK {
      0 => SignMode::None,
      1 => SignMode::Plus,
      2 => SignMode::Space,
      other => return Err(format!("invalid packed sign mode {other}")),
    };
    Ok(Self {
      kind,
      align,
      padding_zeros: flags & PADDING_ZEROS_BIT != 0,
      sign,
      width: (width > 0).then_some(width),
      places: (flags & HAS_PLACES_BIT != 0).then_some(places),
      significant: (flags & HAS_SIGNIFICANT_BIT != 0).then_some(significant),
      limit: (flags & HAS_LIMIT_BIT != 0).then_some(limit),
      group: (flags & HAS_GROUP_BIT != 0).then_some(group),
      summary: flags & SUMMARY_BIT != 0,
      placeholder_align: flags & PLACEHOLDER_ALIGN_BIT != 0,
    })
  }
}

// ==================== Public formatting entry points ====================

/// Format a signed integer.
pub fn format_signed(value: i64, opts: &FormatOptions) -> Result<String, String> {
  check_group(opts)?;
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }
  let negative = value < 0;
  let magnitude = value.unsigned_abs();
  let kind = match opts.kind {
    FormatKind::Default | FormatKind::Decimal => FormatKind::Decimal,
    FormatKind::Hexadecimal => FormatKind::Hexadecimal,
    FormatKind::Octal => FormatKind::Octal,
    FormatKind::Binary => FormatKind::Binary,
    FormatKind::Scientific => {
      return Err("`scientific` is not applicable to integer formatting".to_string());
    }
  };
  let digits = render_integer_digits(magnitude, kind);
  let grouped = match opts.group {
    Some(n) => group_integer_part(&digits, n as usize),
    None => digits,
  };
  layout_numeric(&grouped, negative, opts, Alignment::Right, true, opts.sign)
}

/// Format an unsigned integer. Unsigned values never carry an explicit sign.
pub fn format_unsigned(value: u64, opts: &FormatOptions) -> Result<String, String> {
  check_group(opts)?;
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }
  let kind = match opts.kind {
    FormatKind::Default | FormatKind::Decimal => FormatKind::Decimal,
    FormatKind::Hexadecimal => FormatKind::Hexadecimal,
    FormatKind::Octal => FormatKind::Octal,
    FormatKind::Binary => FormatKind::Binary,
    FormatKind::Scientific => {
      return Err("`scientific` is not applicable to integer formatting".to_string());
    }
  };
  let digits = render_integer_digits(value, kind);
  let grouped = match opts.group {
    Some(n) => group_integer_part(&digits, n as usize),
    None => digits,
  };
  layout_numeric(
    &grouped,
    false,
    opts,
    Alignment::Right,
    true,
    SignMode::None,
  )
}

/// Format a floating-point value.
pub fn format_float(value: f64, opts: &FormatOptions) -> Result<String, String> {
  match opts.kind {
    FormatKind::Default | FormatKind::Decimal | FormatKind::Scientific => {}
    FormatKind::Hexadecimal | FormatKind::Octal | FormatKind::Binary => {
      return Err("integer format kind is not applicable to float formatting".to_string());
    }
  }
  check_group(opts)?;
  check_significant(opts)?;
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }

  if value.is_nan() {
    return pad_special("NaN", opts, Alignment::Right);
  }
  if value.is_infinite() {
    let word = if value.is_sign_negative() {
      "-Infinity"
    } else {
      "Infinity"
    };
    return pad_special(word, opts, Alignment::Right);
  }

  let negative = value.is_sign_negative();
  let abs = value.abs();

  if abs == 0.0 {
    let magnitude = render_zero(opts)?;
    return layout_numeric(
      &magnitude,
      negative,
      opts,
      Alignment::Right,
      true,
      opts.sign,
    );
  }

  let rendered = if opts.places.is_some() || opts.significant.is_some() {
    render_rounded_float(abs, opts)?
  } else {
    render_shortest_float(abs, opts)?
  };
  let grouped = match opts.group {
    Some(n) => group_float(&rendered, n as usize),
    None => rendered,
  };
  layout_numeric(&grouped, negative, opts, Alignment::Right, true, opts.sign)
}

/// Format a boolean.
pub fn format_bool(value: bool, opts: &FormatOptions) -> Result<String, String> {
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }
  let text = if value { "true" } else { "false" };
  Ok(pad_text_field(text, opts, Alignment::Left))
}

/// Format a character from its Unicode code point.
pub fn format_char_string(code: u32, opts: &FormatOptions) -> Result<String, String> {
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }
  let ch = char::from_u32(code)
    .ok_or_else(|| format!("char formatting: invalid Unicode scalar value U+{code:04X}"))?;
  let mut text = String::new();
  text.push(ch);
  Ok(pad_text_field(&text, opts, Alignment::Left))
}

/// Format a byte: two uppercase hexadecimal digits, no prefix.
pub fn format_byte(value: u8, opts: &FormatOptions) -> Result<String, String> {
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }
  Ok(pad_text_field(
    &format!("{value:02X}"),
    opts,
    Alignment::Right,
  ))
}

/// Format a text value: `limit` counts code points; width counts code points.
pub fn format_text(value: &str, opts: &FormatOptions) -> Result<String, String> {
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }
  let limited: String = match opts.limit {
    Some(limit) => {
      let limit = limit as usize;
      let count = value.chars().count();
      if count > limit {
        let mut out: String = value.chars().take(limit).collect();
        out.push_str("...");
        out
      } else {
        value.to_string()
      }
    }
    None => value.to_string(),
  };
  // Only a `summary` placeholder label (flagged by IR generation) follows
  // binary's right alignment; ordinary text fields stay left-aligned even when
  // the enclosing clause carries `summary`.
  let default_align = if opts.placeholder_align {
    Alignment::Right
  } else {
    Alignment::Left
  };
  Ok(pad_text_field(&limited, opts, default_align))
}

/// Format a binary value: uppercase hex, no prefix/brackets; `limit` and
/// `group` count bytes.
pub fn format_binary(bytes: &[u8], opts: &FormatOptions) -> Result<String, String> {
  check_group(opts)?;
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }
  let (prefix_bytes, truncated) = match opts.limit {
    Some(limit) => {
      let limit = limit as usize;
      if bytes.len() > limit {
        (&bytes[..limit], true)
      } else {
        (bytes, false)
      }
    }
    None => (bytes, false),
  };

  let body = match opts.group {
    Some(group) => {
      let group = group as usize;
      let mut out = String::new();
      for (index, chunk) in prefix_bytes.chunks(group).enumerate() {
        if index > 0 {
          out.push(' ');
        }
        for byte in chunk {
          out.push_str(&format!("{byte:02X}"));
        }
      }
      out
    }
    None => {
      let mut out = String::with_capacity(prefix_bytes.len() * 2);
      for byte in prefix_bytes {
        out.push_str(&format!("{byte:02X}"));
      }
      out
    }
  };

  let mut rendered = body;
  if truncated {
    rendered.push_str("...");
  }
  // `padding zeros` is not applicable to binary: use spaces for width.
  let mut binary_opts = *opts;
  binary_opts.padding_zeros = false;
  Ok(pad_text_field(&rendered, &binary_opts, Alignment::Right))
}

/// Format a pointer address for `debug`: `0x` plus uppercase hex, null `0x0`.
pub fn format_pointer(address: u64, opts: &FormatOptions) -> Result<String, String> {
  if check_width(opts)? {
    return Err("formatting width exceeds the supported limit".to_string());
  }
  let text = if address == 0 {
    "0x0".to_string()
  } else {
    format!("0x{address:X}")
  };
  let mut pointer_opts = *opts;
  pointer_opts.padding_zeros = false;
  Ok(pad_text_field(&text, &pointer_opts, Alignment::Right))
}

// ==================== Validation helpers ====================

/// Digit at `index`, treating positions past the end as a trailing zero.
fn digit_at(digits: &[u8], index: usize) -> u8 {
  match digits.get(index) {
    Some(digit) => *digit,
    None => 0,
  }
}

/// Explicit alignment when given, otherwise the value type's default.
fn align_or(align: Option<Alignment>, default: Alignment) -> Alignment {
  match align {
    Some(alignment) => alignment,
    None => default,
  }
}

fn check_group(opts: &FormatOptions) -> Result<(), String> {
  if let Some(group) = opts.group
    && group == 0
  {
    return Err("`group` requires a value of at least 1 (got 0)".to_string());
  }
  Ok(())
}

fn check_significant(opts: &FormatOptions) -> Result<(), String> {
  if let Some(significant) = opts.significant
    && significant == 0
  {
    return Err("`significant` requires a value of at least 1 (got 0)".to_string());
  }
  Ok(())
}

/// True when width/padding alone requires more than the supported output size.
fn check_width(opts: &FormatOptions) -> Result<bool, String> {
  Ok(opts.width.is_some_and(|w| w as u64 > MAX_OUTPUT_CHARS))
}

// ==================== Integer formatting ====================

fn render_integer_digits(value: u64, kind: FormatKind) -> String {
  match kind {
    FormatKind::Hexadecimal => format!("{value:X}"),
    FormatKind::Octal => format!("{value:o}"),
    FormatKind::Binary => format!("{value:b}"),
    FormatKind::Default | FormatKind::Decimal | FormatKind::Scientific => format!("{value}"),
  }
}

/// Insert a space every `group` digits from the right of an integer digit
/// string.
fn group_integer_part(digits: &str, group: usize) -> String {
  let chars: Vec<char> = digits.chars().collect();
  let len = chars.len();
  if group == 0 || len <= group {
    return digits.to_string();
  }
  let mut out = String::with_capacity(len + len / group);
  let first = len % group;
  let mut index = 0usize;
  if first != 0 {
    for _ in 0..first {
      out.push(chars[index]);
      index += 1;
    }
    if index < len {
      out.push(' ');
    }
  }
  let mut since = 0usize;
  while index < len {
    if since == group {
      out.push(' ');
      since = 0;
    }
    out.push(chars[index]);
    index += 1;
    since += 1;
  }
  out
}

/// Group a rendered float/hex digit string.
///
/// The integer part groups right-to-left; the fractional part groups
/// left-to-right from the decimal point. A scientific exponent is never
/// grouped.
fn group_float(rendered: &str, group: usize) -> String {
  if group == 0 {
    return rendered.to_string();
  }
  let (mantissa, exponent) = match rendered.find('e') {
    Some(index) => (&rendered[..index], &rendered[index..]),
    None => (rendered, ""),
  };
  let (int_part, frac_part) = match mantissa.find('.') {
    Some(index) => (&mantissa[..index], Some(&mantissa[index + 1..])),
    None => (mantissa, None),
  };
  let mut out = group_integer_part(int_part, group);
  if let Some(frac) = frac_part {
    out.push('.');
    let chars: Vec<char> = frac.chars().collect();
    for (index, ch) in chars.iter().enumerate() {
      if index > 0 && index % group == 0 {
        out.push(' ');
      }
      out.push(*ch);
    }
  }
  out.push_str(exponent);
  out
}

// ==================== Floating-point rendering ====================

fn render_zero(opts: &FormatOptions) -> Result<String, String> {
  let kind = opts.kind;
  let magnitude = if let Some(places) = opts.places {
    let zeros = fill_zeros_string(places as u64)?;
    let mantissa = if places > 0 {
      format!("0.{zeros}")
    } else {
      "0".to_string()
    };
    if kind == FormatKind::Scientific {
      format!("{mantissa}e+00")
    } else {
      mantissa
    }
  } else if let Some(significant) = opts.significant {
    match kind {
      FormatKind::Scientific => {
        let pads = significant.saturating_sub(1) as u64;
        if significant > 1 {
          format!("0.{}e+00", fill_zeros_string(pads)?)
        } else {
          "0e+00".to_string()
        }
      }
      _ => "0".to_string(),
    }
  } else if kind == FormatKind::Scientific {
    "0e+00".to_string()
  } else {
    "0".to_string()
  };
  Ok(magnitude)
}

fn fill_zeros_string(count: u64) -> Result<String, String> {
  if count > MAX_OUTPUT_CHARS {
    return Err("formatting precision exceeds the supported limit".to_string());
  }
  Ok("0".repeat(count as usize))
}

/// Render a finite non-zero float without places/significant, using the
/// shortest round-trip digits.
fn render_shortest_float(abs: f64, opts: &FormatOptions) -> Result<String, String> {
  match opts.kind {
    FormatKind::Decimal => {
      let (digits, point_pos) = shortest_decimal(abs)?;
      let rendered = render_fixed_digits(&digits, point_pos);
      check_output_len(&rendered)?;
      Ok(rendered)
    }
    FormatKind::Scientific => {
      let (digits, point_pos) = shortest_decimal(abs)?;
      let rendered = render_scientific_digits(&digits, point_pos - 1, false);
      check_output_len(&rendered)?;
      Ok(rendered)
    }
    FormatKind::Default => render_legacy_shortest_float(abs),
    FormatKind::Hexadecimal | FormatKind::Octal | FormatKind::Binary => {
      Err("integer format kind is not applicable to float formatting".to_string())
    }
  }
}

/// The existing Lale default float spelling (LDP-0014 requires it unchanged):
/// Ryu's shortest round-trip output with `.0` stripped, and magnitudes in
/// `[1e-5, 1e-4)` rewritten from `0.0000...` to `d[.ddd]e-5` because Lale uses
/// scientific notation below `1e-4`. Exponents carry no `+` sign and are not
/// zero-padded in this default mode.
fn render_legacy_shortest_float(abs: f64) -> Result<String, String> {
  let mut buffer = ryu::Buffer::new();
  let printed = buffer.format(abs).to_string();
  if let Some(stripped) = printed.strip_suffix(".0") {
    check_output_len(stripped)?;
    return Ok(stripped.to_string());
  }
  if let Some(significant) = printed.strip_prefix("0.0000") {
    let mut out = String::with_capacity(significant.len() + 4);
    if let Some(first) = significant.chars().next() {
      out.push(first);
      let rest = &significant[first.len_utf8()..];
      if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
      }
    }
    out.push_str("e-5");
    check_output_len(&out)?;
    return Ok(out);
  }
  check_output_len(&printed)?;
  Ok(printed)
}

/// Render a finite non-zero float using the exact-binary rounding contract.
fn render_rounded_float(abs: f64, opts: &FormatOptions) -> Result<String, String> {
  let exact = exact_decimal(abs)?;
  let e_orig = exact.point_pos - 1;

  let rounding_exponent = if let Some(places) = opts.places {
    if opts.kind == FormatKind::Scientific {
      e_orig - places as i64
    } else {
      -(places as i64)
    }
  } else if let Some(significant) = opts.significant {
    e_orig - significant as i64 + 1
  } else {
    // Caller guarantees one of the two is present.
    return Err("internal formatting error: missing rounding modifier".to_string());
  };

  let rounded = round_exact(&exact, rounding_exponent)?;
  if rounded.zero {
    // A finite non-zero value rounded to zero still follows the zero spelling
    // rules; the caller keeps the original sign.
    return render_zero(opts);
  }

  let e_res = rounded.point_pos - 1;
  let rendered = if let Some(places) = opts.places {
    if opts.kind == FormatKind::Scientific {
      let digits = take_digits(&rounded.digits, places as usize + 1)?;
      render_scientific_fixed_places(&digits, e_res, places as usize)
    } else {
      render_fixed_places(&rounded.digits, rounded.point_pos, places as usize)?
    }
  } else if let Some(significant) = opts.significant {
    let digits = take_digits(&rounded.digits, significant as usize)?;
    let use_scientific = match opts.kind {
      FormatKind::Decimal => false,
      FormatKind::Scientific => true,
      FormatKind::Default => !(-4..=15).contains(&e_res),
      FormatKind::Hexadecimal | FormatKind::Octal | FormatKind::Binary => {
        return Err("integer format kind is not applicable to float formatting".to_string());
      }
    };
    if use_scientific {
      render_scientific_significant(&digits, e_res)
    } else {
      render_fixed_significant(&digits, rounded.point_pos)
    }
  } else {
    return Err("internal formatting error: missing rounding modifier".to_string());
  };
  check_output_len(&rendered)?;
  Ok(rendered)
}

/// Parse Ryu's shortest round-trip output into significant digits and the
/// decimal-point position (digits before the point).
fn shortest_decimal(abs: f64) -> Result<(Vec<u8>, i64), String> {
  let mut buffer = ryu::Buffer::new();
  let printed = buffer.format(abs).to_string();
  let mut text = printed.as_str();
  if let Some(rest) = text.strip_suffix(".0") {
    text = rest;
  }
  let (mantissa, exp10) = match text.find(['e', 'E']) {
    Some(index) => {
      let exp: i64 = text[index + 1..]
        .parse()
        .map_err(|_| format!("invalid shortest float exponent in '{printed}'"))?;
      (&text[..index], exp)
    }
    None => (text, 0),
  };
  let (int_part, frac_part) = match mantissa.find('.') {
    Some(index) => (&mantissa[..index], &mantissa[index + 1..]),
    None => (mantissa, ""),
  };
  let mut digits: Vec<u8> = Vec::with_capacity(mantissa.len());
  for ch in int_part.chars().chain(frac_part.chars()) {
    if let Some(d) = ch.to_digit(10) {
      digits.push(d as u8);
    }
  }
  let mut point_pos = int_part.chars().count() as i64 + exp10;
  let leading = digits.iter().take_while(|&&d| d == 0).count();
  if leading == digits.len() {
    return Err("internal error: shortest decimal for zero".to_string());
  }
  digits.drain(..leading);
  point_pos -= leading as i64;
  Ok((digits, point_pos))
}

fn render_fixed_digits(digits: &[u8], point_pos: i64) -> String {
  let digit_str: String = digits.iter().map(|d| (b'0' + d) as char).collect();
  if point_pos <= 0 {
    let zeros = (-point_pos) as usize;
    format!("0.{}{}", "0".repeat(zeros), digit_str)
  } else if point_pos as usize >= digits.len() {
    let trailing = point_pos as usize - digits.len();
    format!("{}{}", digit_str, "0".repeat(trailing))
  } else {
    let pos = point_pos as usize;
    format!("{}.{}", &digit_str[..pos], &digit_str[pos..])
  }
}

fn render_scientific_digits(digits: &[u8], exponent: i64, force_fraction: bool) -> String {
  let mut out = String::new();
  if let Some(first) = digits.first() {
    out.push((b'0' + first) as char);
  }
  if digits.len() > 1 {
    out.push('.');
    for digit in &digits[1..] {
      out.push((b'0' + digit) as char);
    }
  } else if force_fraction {
    out.push_str(".0");
  }
  out.push_str(&format_exponent(exponent));
  out
}

fn format_exponent(exponent: i64) -> String {
  let sign = if exponent < 0 { '-' } else { '+' };
  format!("e{sign}{:02}", exponent.abs())
}

fn take_digits(digits: &[u8], count: usize) -> Result<Vec<u8>, String> {
  if count as u64 > MAX_OUTPUT_CHARS {
    return Err("formatting precision exceeds the supported limit".to_string());
  }
  let mut out = Vec::with_capacity(count);
  for index in 0..count {
    out.push(digit_at(digits, index));
  }
  Ok(out)
}

fn render_scientific_fixed_places(digits: &[u8], exponent: i64, places: usize) -> String {
  let mut out = String::new();
  if let Some(first) = digits.first() {
    out.push((b'0' + first) as char);
  }
  if places > 0 {
    out.push('.');
    for index in 0..places {
      let digit = digit_at(digits, index + 1);
      out.push((b'0' + digit) as char);
    }
  }
  out.push_str(&format_exponent(exponent));
  out
}

fn render_scientific_significant(digits: &[u8], exponent: i64) -> String {
  render_scientific_digits(digits, exponent, false)
}

fn render_fixed_places(digits: &[u8], point_pos: i64, places: usize) -> Result<String, String> {
  let digit_char = |d: u8| (b'0' + d) as char;
  let integer_part = if point_pos > 0 {
    let int_len = point_pos as usize;
    if int_len as u64 > MAX_OUTPUT_CHARS {
      return Err("formatting width exceeds the supported limit".to_string());
    }
    let mut out = String::with_capacity(int_len);
    for index in 0..int_len {
      out.push(digit_char(digit_at(digits, index)));
    }
    out
  } else {
    "0".to_string()
  };
  if places == 0 {
    return Ok(integer_part);
  }
  let mut frac = String::with_capacity(places);
  if point_pos > 0 {
    let start = point_pos as usize;
    for index in 0..places {
      frac.push(digit_char(digit_at(digits, start + index)));
    }
  } else {
    let leading = (-point_pos) as usize;
    for _ in 0..leading {
      frac.push('0');
    }
    for index in 0..places.saturating_sub(leading) {
      frac.push(digit_char(digit_at(digits, index)));
    }
  }
  Ok(format!("{integer_part}.{frac}"))
}

fn render_fixed_significant(digits: &[u8], point_pos: i64) -> String {
  let digit_char = |d: u8| (b'0' + d) as char;
  if point_pos <= 0 {
    let leading = (-point_pos) as usize;
    let mut frac = String::with_capacity(leading + digits.len());
    for _ in 0..leading {
      frac.push('0');
    }
    for digit in digits {
      frac.push(digit_char(*digit));
    }
    return format!("0.{frac}");
  }
  let int_len = point_pos as usize;
  let mut int_part = String::with_capacity(int_len);
  for index in 0..int_len {
    int_part.push(digit_char(digit_at(digits, index)));
  }
  if int_len >= digits.len() {
    return int_part;
  }
  let mut frac = String::new();
  for digit in &digits[int_len..] {
    frac.push(digit_char(*digit));
  }
  format!("{int_part}.{frac}")
}

// ==================== Exact binary-to-decimal expansion ====================

/// Exact decimal expansion of a finite non-zero `f64`.
///
/// `digits` holds decimal digits without leading zeros; `point_pos` is the
/// number of digits before the decimal point (may be zero or negative).
#[derive(Debug, Clone)]
struct ExactDecimal {
  digits: Vec<u8>,
  point_pos: i64,
}

/// A rounded exact decimal value.
#[derive(Debug, Clone)]
struct RoundedDecimal {
  digits: Vec<u8>,
  point_pos: i64,
  zero: bool,
}

fn exact_decimal(abs: f64) -> Result<ExactDecimal, String> {
  const FRAC_MASK: u64 = (1u64 << 52) - 1;
  let bits = abs.to_bits();
  let exp_bits = ((bits >> 52) & 0x7ff) as i32;
  let frac = bits & FRAC_MASK;
  let (mantissa, exp2) = if exp_bits == 0 {
    (frac, -1074i32)
  } else {
    (frac | (1u64 << 52), exp_bits - 1023 - 52)
  };
  if mantissa == 0 {
    return Err("internal error: exact_decimal called with zero".to_string());
  }

  let mut big = BigUint::from_u64(mantissa);
  let point_pos: i64 = if exp2 >= 0 {
    for _ in 0..exp2 {
      big.mul_small(2);
    }
    big.decimal_len() as i64
  } else {
    let k = (-exp2) as u32;
    for _ in 0..k {
      big.mul_small(5);
    }
    big.decimal_len() as i64 - k as i64
  };
  let text = big.to_decimal_string();
  let digits: Vec<u8> = text.bytes().map(|b| b - b'0').collect();
  Ok(ExactDecimal { digits, point_pos })
}

/// Round an exact decimal value at decimal position `10^rounding_exponent`
/// using round-half-to-even.
fn round_exact(exact: &ExactDecimal, rounding_exponent: i64) -> Result<RoundedDecimal, String> {
  let k_i64 = exact.point_pos - rounding_exponent;
  if k_i64 > MAX_OUTPUT_CHARS as i64 {
    return Err("formatting precision exceeds the supported limit".to_string());
  }
  if k_i64 <= 0 {
    // No digit at or above the rounding position. The only way to round up is
    // an exact `k == 0` case whose first digit is above 5, or exactly 5 with a
    // nonzero remainder (the kept value is 0, which is even).
    let up = k_i64 == 0 && {
      let first = digit_at(&exact.digits, 0);
      let rest_nonzero = exact.digits.iter().skip(1).any(|&d| d != 0);
      first > 5 || (first == 5 && rest_nonzero)
    };
    if up {
      return Ok(RoundedDecimal {
        digits: vec![1],
        point_pos: rounding_exponent + 1,
        zero: false,
      });
    }
    return Ok(RoundedDecimal {
      digits: Vec::new(),
      point_pos: rounding_exponent,
      zero: true,
    });
  }

  let k = k_i64 as usize;
  let mut out: Vec<u8> = Vec::with_capacity(k);
  for index in 0..k {
    out.push(digit_at(&exact.digits, index));
  }
  let next = digit_at(&exact.digits, k);
  let rest_nonzero = exact.digits.iter().skip(k + 1).any(|&d| d != 0);
  let last_kept = match out.last() {
    Some(digit) => *digit,
    None => 0,
  };
  let up = next > 5 || (next == 5 && (rest_nonzero || last_kept % 2 == 1));

  let mut point_pos = exact.point_pos;
  if up {
    let mut index = out.len();
    let mut carried = false;
    while index > 0 {
      index -= 1;
      if out[index] == 9 {
        out[index] = 0;
      } else {
        out[index] += 1;
        carried = true;
        break;
      }
    }
    if !carried {
      out.insert(0, 1);
      point_pos += 1;
    }
  }

  // A result whose first significant digit is zero means the kept part was all
  // zeros; rounding to zero has already been handled when no digit was kept.
  if digit_at(&out, 0) == 0 {
    return Ok(RoundedDecimal {
      digits: Vec::new(),
      point_pos: rounding_exponent,
      zero: true,
    });
  }

  Ok(RoundedDecimal {
    digits: out,
    point_pos,
    zero: false,
  })
}

/// Minimal non-negative big integer, base 1e9 little-endian.
struct BigUint {
  limbs: Vec<u32>,
}

impl BigUint {
  const BASE: u64 = 1_000_000_000;

  fn from_u64(mut value: u64) -> Self {
    let mut limbs = Vec::new();
    while value > 0 {
      limbs.push((value % Self::BASE) as u32);
      value /= Self::BASE;
    }
    if limbs.is_empty() {
      limbs.push(0);
    }
    Self { limbs }
  }

  fn mul_small(&mut self, factor: u32) {
    let mut carry: u64 = 0;
    for limb in &mut self.limbs {
      let product = *limb as u64 * factor as u64 + carry;
      *limb = (product % Self::BASE) as u32;
      carry = product / Self::BASE;
    }
    while carry > 0 {
      self.limbs.push((carry % Self::BASE) as u32);
      carry /= Self::BASE;
    }
  }

  fn decimal_len(&self) -> usize {
    let top = match self.limbs.last() {
      Some(limb) => *limb,
      None => 0,
    };
    let top_len = top.to_string().len();
    (self.limbs.len().saturating_sub(1)) * 9 + top_len
  }

  fn to_decimal_string(&self) -> String {
    let mut out = String::new();
    if let Some((top, rest)) = self.limbs.split_last() {
      out.push_str(&top.to_string());
      for limb in rest.iter().rev() {
        out.push_str(&format!("{limb:09}"));
      }
    }
    if out.is_empty() {
      out.push('0');
    }
    out
  }
}

// ==================== Layout (width, padding, signs) ====================

fn check_output_len(rendered: &str) -> Result<(), String> {
  if rendered.len() as u64 > MAX_OUTPUT_CHARS {
    return Err("formatting output exceeds the supported limit".to_string());
  }
  Ok(())
}

/// Apply sign, zero padding, and space alignment to a numeric magnitude.
///
/// `magnitude` is the rendered unsigned value, already grouped.
fn layout_numeric(
  magnitude: &str,
  negative: bool,
  opts: &FormatOptions,
  default_align: Alignment,
  allow_zero_padding: bool,
  sign_mode: SignMode,
) -> Result<String, String> {
  let prefix = if negative {
    "-"
  } else {
    match sign_mode {
      SignMode::Plus => "+",
      SignMode::Space => " ",
      SignMode::None => "",
    }
  };
  if let Some(width) = opts.width {
    let width = width as usize;
    let total_len = prefix.chars().count() + magnitude.chars().count();
    if opts.padding_zeros && allow_zero_padding {
      let pads = width.saturating_sub(total_len);
      if pads as u64 > MAX_OUTPUT_CHARS {
        return Err("formatting width exceeds the supported limit".to_string());
      }
      let mut out = String::with_capacity(width);
      out.push_str(prefix);
      for _ in 0..pads {
        out.push('0');
      }
      out.push_str(magnitude);
      return Ok(out);
    }
    let full = format!("{prefix}{magnitude}");
    return Ok(pad_to_width(
      &full,
      width,
      align_or(opts.align, default_align),
    ));
  }
  Ok(format!("{prefix}{magnitude}"))
}

/// Pad a text-style field with spaces (width minimum; never truncates).
fn pad_text_field(text: &str, opts: &FormatOptions, default_align: Alignment) -> String {
  match opts.width {
    Some(width) => pad_to_width(text, width as usize, align_or(opts.align, default_align)),
    None => text.to_string(),
  }
}

/// Special values (NaN/Infinity): spaces only, zero padding and sign ignored.
fn pad_special(
  text: &str,
  opts: &FormatOptions,
  default_align: Alignment,
) -> Result<String, String> {
  let mut special = *opts;
  special.padding_zeros = false;
  Ok(pad_text_field(text, &special, default_align))
}

fn pad_to_width(text: &str, width: usize, align: Alignment) -> String {
  let len = text.chars().count();
  if width <= len {
    return text.to_string();
  }
  let padding = width - len;
  match align {
    Alignment::Left => {
      let mut out = String::with_capacity(width);
      out.push_str(text);
      for _ in 0..padding {
        out.push(' ');
      }
      out
    }
    Alignment::Right => {
      let mut out = String::with_capacity(width);
      for _ in 0..padding {
        out.push(' ');
      }
      out.push_str(text);
      out
    }
    Alignment::Center => {
      let left = padding.div_ceil(2);
      let right = padding - left;
      let mut out = String::with_capacity(width);
      for _ in 0..left {
        out.push(' ');
      }
      out.push_str(text);
      for _ in 0..right {
        out.push(' ');
      }
      out
    }
  }
}

#[cfg(test)]
mod tests {
  #![allow(clippy::unwrap_used, clippy::expect_used)]

  use super::*;

  fn options() -> FormatOptions {
    FormatOptions::default()
  }

  #[test]
  fn integer_default_and_signs() {
    let mut opts = options();
    assert_eq!(format_signed(-42, &opts).unwrap(), "-42");
    opts.sign = SignMode::Plus;
    assert_eq!(format_signed(42, &opts).unwrap(), "+42");
    opts.sign = SignMode::Space;
    assert_eq!(format_signed(42, &opts).unwrap(), " 42");
  }

  #[test]
  fn integer_bases_and_signed_minimum() {
    let mut opts = options();
    opts.kind = FormatKind::Hexadecimal;
    assert_eq!(format_signed(-255, &opts).unwrap(), "-FF");
    assert_eq!(format_signed(i64::MIN, &opts).unwrap(), "-8000000000000000");
    assert_eq!(
      format_unsigned(u64::MAX, &opts).unwrap(),
      "FFFFFFFFFFFFFFFF"
    );
    opts.kind = FormatKind::Octal;
    assert_eq!(format_signed(-8, &opts).unwrap(), "-10");
    opts.kind = FormatKind::Binary;
    assert_eq!(format_signed(-5, &opts).unwrap(), "-101");
  }

  #[test]
  fn integer_grouping_and_zero_padding() {
    let mut opts = options();
    opts.group = Some(3);
    assert_eq!(format_unsigned(1234, &opts).unwrap(), "1 234");
    opts.width = Some(8);
    opts.padding_zeros = true;
    assert_eq!(format_unsigned(1234, &opts).unwrap(), "0001 234");
    assert_eq!(format_signed(-1234, &opts).unwrap(), "-001 234");
  }

  #[test]
  fn sign_space_with_zero_padding() {
    let mut opts = options();
    opts.sign = SignMode::Space;
    opts.width = Some(4);
    opts.padding_zeros = true;
    assert_eq!(format_signed(42, &opts).unwrap(), " 042");
    assert_eq!(format_signed(-42, &opts).unwrap(), "-042");
  }

  #[test]
  fn center_puts_remainder_on_the_left() {
    let mut opts = options();
    opts.width = Some(6);
    opts.align = Some(Alignment::Center);
    assert_eq!(format_text("abc", &opts).unwrap(), "  abc ");
  }

  #[test]
  fn float_default_shortest_and_threshold() {
    let opts = options();
    assert_eq!(format_float(21.0, &opts).unwrap(), "21");
    assert_eq!(format_float(0.0001, &opts).unwrap(), "0.0001");
    assert_eq!(format_float(1e20, &opts).unwrap(), "1e20");
    assert_eq!(format_float(0.00001, &opts).unwrap(), "1e-5");
    assert_eq!(format_float(-0.0, &opts).unwrap(), "-0");
  }

  #[test]
  fn float_places_round_half_even() {
    let mut opts = options();
    opts.places = Some(0);
    assert_eq!(format_float(2.5, &opts).unwrap(), "2");
    assert_eq!(format_float(3.5, &opts).unwrap(), "4");
    opts.places = Some(1);
    assert_eq!(format_float(-0.001, &opts).unwrap(), "-0.0");
    assert_eq!(format_float(9.99, &opts).unwrap(), "10.0");
  }

  #[test]
  fn float_significant_fixed_and_scientific() {
    let mut opts = options();
    opts.significant = Some(4);
    assert_eq!(format_float(1.2, &opts).unwrap(), "1.200");
    opts.significant = Some(3);
    assert_eq!(format_float(1234.5, &opts).unwrap(), "1230");
    assert_eq!(format_float(0.0, &opts).unwrap(), "0");
    opts.kind = FormatKind::Scientific;
    opts.significant = Some(4);
    assert_eq!(format_float(0.0, &opts).unwrap(), "0.000e+00");
  }

  #[test]
  fn float_notation_selected_after_rounding() {
    let mut opts = options();
    opts.significant = Some(1);
    // Just below 1e-4 rounds up to 1e-4, which is fixed.
    assert_eq!(format_float(0.0000999999, &opts).unwrap(), "0.0001");
  }

  #[test]
  fn float_zero_spellings() {
    let mut opts = options();
    opts.kind = FormatKind::Scientific;
    assert_eq!(format_float(0.0, &opts).unwrap(), "0e+00");
    opts.places = Some(2);
    assert_eq!(format_float(-0.0, &opts).unwrap(), "-0.00e+00");
  }

  #[test]
  fn float_special_values() {
    let mut opts = options();
    opts.width = Some(10);
    opts.sign = SignMode::Plus;
    opts.padding_zeros = true;
    assert_eq!(format_float(f64::INFINITY, &opts).unwrap(), "  Infinity");
    assert_eq!(format_float(f64::NAN, &opts).unwrap(), "       NaN");
    opts.align = Some(Alignment::Left);
    assert_eq!(
      format_float(f64::NEG_INFINITY, &opts).unwrap(),
      "-Infinity "
    );
  }

  #[test]
  fn float_grouping_and_width() {
    let mut opts = options();
    opts.group = Some(2);
    assert_eq!(format_float(1234.5678, &opts).unwrap(), "12 34.56 78");
    opts.kind = FormatKind::Scientific;
    opts.places = Some(2);
    assert_eq!(format_float(1.23456e5, &opts).unwrap(), "1.23e+05");
  }

  #[test]
  fn subnormal_is_not_flushed_to_zero() {
    let opts = options();
    let rendered = format_float(f64::MIN_POSITIVE / 2.0, &opts).unwrap();
    assert!(rendered.starts_with("1.1125369292536007e-308"));
  }

  #[test]
  fn binary_formatting() {
    let mut opts = options();
    let bytes = [0x01, 0x02, 0xAF];
    assert_eq!(format_binary(&bytes, &opts).unwrap(), "0102AF");
    opts.limit = Some(2);
    assert_eq!(format_binary(&bytes, &opts).unwrap(), "0102...");
    opts.limit = Some(2);
    opts.group = Some(1);
    assert_eq!(format_binary(&bytes, &opts).unwrap(), "01 02...");
    opts.limit = Some(0);
    opts.group = None;
    assert_eq!(format_binary(&bytes, &opts).unwrap(), "...");
    opts.limit = Some(0);
    assert_eq!(format_binary(&[], &opts).unwrap(), "");
  }

  #[test]
  fn byte_and_pointer_formatting() {
    let opts = options();
    assert_eq!(format_byte(0x50, &opts).unwrap(), "50");
    assert_eq!(format_byte(0x0A, &opts).unwrap(), "0A");
    assert_eq!(format_pointer(0, &opts).unwrap(), "0x0");
    assert_eq!(format_pointer(0x1234ABCD, &opts).unwrap(), "0x1234ABCD");
  }

  #[test]
  fn text_limit_and_width() {
    let mut opts = options();
    opts.limit = Some(3);
    assert_eq!(format_text("abcde", &opts).unwrap(), "abc...");
    opts.limit = Some(3);
    assert_eq!(format_text("abc", &opts).unwrap(), "abc");
    opts.limit = Some(0);
    assert_eq!(format_text("abc", &opts).unwrap(), "...");
    opts.limit = None;
    opts.width = Some(5);
    assert_eq!(format_text("ab", &opts).unwrap(), "ab   ");
  }

  #[test]
  fn runtime_zero_group_and_significant_are_errors() {
    let mut opts = options();
    opts.group = Some(0);
    assert!(format_unsigned(1, &opts).is_err());
    opts.group = None;
    opts.significant = Some(0);
    assert!(format_float(1.0, &opts).is_err());
  }
}
