//! Lina numbers.
//!
//! Numbers are exact decimals (an unscaled integer and a scale): they
//! keep the scale they were written with (`1.20E+5` stays `1.20E+5`), and
//! divide to 34 significant digits. Functions computed in binary floating
//! point (`sqrt`, the trigonometric functions) produce the shortest
//! decimal that round-trips to the result, so `sqrt(2) * 2` is the
//! exact decimal product `2.8284271247461902`.
//!
//! Two operand rules are visible in printed results:
//! - `+`, `-` and `*` on two integral values that fit in 64 bits compute
//!   with integers, so `1e2 * 1` is `100` while `1e2 * 1.5` is `1.5E+2`.
//! - `/` on two integral values that fit in 32 bits divides integers;
//!   otherwise it keeps `BigDecimal`'s preferred scale, so `120 / 1.2` is
//!   `1.0E+2` and `1e10 / 1` stays `1E+10`.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use bigdecimal::{BigDecimal, RoundingMode};
use num_bigint::{BigInt, Sign};
use num_traits::{Signed, ToPrimitive, Zero};

/// Significant digits kept by division (the precision of IEEE 754 decimal128).
pub const DIVISION_PRECISION: u64 = 34;

#[derive(Clone)]
pub struct Number(Inner);

#[derive(Clone)]
enum Inner {
    Plain(Repr),
    /// A number read from a document together with the text it was written
    /// as (`1.50`, `1.0E-12`). It behaves exactly like `value`; only a
    /// writer that preserves number text (JSON) prints the text. Results of
    /// operations never carry text.
    Source(Arc<Sourced>),
}

#[derive(Clone)]
enum Repr {
    /// An integer with scale 0, the common case.
    Int(i64),
    /// `unscaled × 10^-scale` with a scale of 1 to [`SMALL_SCALE`]: most
    /// decimals in documents (`12.50`), kept without a heap allocation.
    Small { unscaled: i64, scale: u8 },
    /// Any other exact decimal.
    Decimal(Arc<BigDecimal>),
}

/// The largest scale of [`Repr::Small`].
const SMALL_SCALE: u8 = 18;

impl Repr {
    fn compact(&self) -> Option<(i64, u8)> {
        match self {
            Repr::Int(value) => Some((*value, 0)),
            Repr::Small { unscaled, scale } => Some((*unscaled, *scale)),
            Repr::Decimal(_) => None,
        }
    }

    /// Compact values are at most 18 places apart. Scaling an i64 by
    /// 10^18 and adding a second i64 both fit in i128.
    fn aligned(&self, other: &Self) -> Option<(i128, i128, u8)> {
        let (a, sa) = self.compact()?;
        let (b, sb) = other.compact()?;
        let (a, b) = (i128::from(a), i128::from(b));
        Some(match sa.cmp(&sb) {
            Ordering::Equal => (a, b, sa),
            Ordering::Less => (a * 10_i128.pow(u32::from(sb - sa)), b, sb),
            Ordering::Greater => (a, b * 10_i128.pow(u32::from(sa - sb)), sa),
        })
    }

    /// The value as a big decimal, for the operations that need one.
    fn big(&self) -> std::borrow::Cow<'_, BigDecimal> {
        match self {
            Repr::Int(value) => std::borrow::Cow::Owned(BigDecimal::from(*value)),
            Repr::Small { unscaled, scale } => {
                std::borrow::Cow::Owned(BigDecimal::new(BigInt::from(*unscaled), i64::from(*scale)))
            }
            Repr::Decimal(value) => std::borrow::Cow::Borrowed(value),
        }
    }
}

struct Sourced {
    value: Repr,
    text: Box<str>,
}

/// Why an arithmetic operation has no result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArithmeticError {
    DivisionByZero,
    /// The result would be unreasonably large, for example `10 pow 1e12`.
    Overflow,
    NotFinite,
}

impl fmt::Display for ArithmeticError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ArithmeticError::DivisionByZero => "division by zero",
            ArithmeticError::Overflow => "numeric overflow",
            ArithmeticError::NotFinite => "result is not a finite number",
        })
    }
}

impl std::error::Error for ArithmeticError {}

/// The most decimal digits a result may have, in all and in its integer
/// part. Keeps `10 pow 1000000000` from exhausting memory.
pub const MAX_DIGITS: u64 = 100_000;

/// The largest scale (positive or negative) arithmetic may produce.
const MAX_SCALE: i64 = 10_000_000;

impl Number {
    pub const ZERO: Number = Number::plain(Repr::Int(0));
    pub const ONE: Number = Number::plain(Repr::Int(1));

    /// The representation, looking through source text.
    fn repr(&self) -> &Repr {
        match &self.0 {
            Inner::Plain(repr) => repr,
            Inner::Source(sourced) => &sourced.value,
        }
    }

    const fn plain(repr: Repr) -> Number {
        Number(Inner::Plain(repr))
    }

    /// `number` remembering the text it was read from. The text must be a
    /// literal for the same value; it is not checked.
    pub fn with_source_text(number: Number, text: &str) -> Number {
        Number(Inner::Source(Arc::new(Sourced {
            value: number.repr().clone(),
            text: text.into(),
        })))
    }

    /// The text this number was read from, when a reader kept it.
    pub fn source_text(&self) -> Option<&str> {
        match &self.0 {
            Inner::Source(sourced) => Some(&sourced.text),
            Inner::Plain(_) => None,
        }
    }

    /// The number without source text.
    pub fn canonical(&self) -> Number {
        match &self.0 {
            Inner::Source(sourced) => Number::plain(sourced.value.clone()),
            Inner::Plain(_) => self.clone(),
        }
    }

    /// The stored integer, without rescaling a decimal or inspecting
    /// arbitrary-precision digits. A decimal such as 1.0 retains its scale.
    #[inline]
    pub fn small_integer(&self) -> Option<i64> {
        match self.repr() {
            Repr::Int(n) => Some(*n),
            _ => None,
        }
    }

    pub fn from_i64(value: i64) -> Number {
        Number::plain(Repr::Int(value))
    }

    /// The exact value `unscaled × 10^-scale`, retaining fractional zeros.
    pub fn from_scaled_i64(unscaled: i64, scale: u8) -> Number {
        if scale == 0 {
            Number::from_i64(unscaled)
        } else if scale <= SMALL_SCALE && unscaled != i64::MIN {
            Number::plain(Repr::Small { unscaled, scale })
        } else {
            Number::plain(Repr::Decimal(Arc::new(BigDecimal::new(
                BigInt::from(unscaled),
                i64::from(scale),
            ))))
        }
    }

    pub fn from_u64(value: u64) -> Number {
        match i64::try_from(value) {
            Ok(value) => Number::plain(Repr::Int(value)),
            Err(_) => Number::from_decimal(BigDecimal::from(value)),
        }
    }

    pub fn from_usize(value: usize) -> Number {
        Number::from_u64(value as u64)
    }

    /// The shortest decimal that round-trips to a floating point
    /// number (`1.0E16`, `0.1`), or `None` for NaN and infinities.
    pub fn from_f64(value: f64) -> Option<Number> {
        if !value.is_finite() {
            return None;
        }
        Some(Number::from_decimal(float_to_decimal(value)))
    }

    pub fn from_decimal(value: BigDecimal) -> Number {
        let (digits, scale) = value.as_bigint_and_scale();
        if let Some(int) = digits.to_i64()
            && let Ok(scale @ 0..=SMALL_SCALE) = u8::try_from(scale)
            && (scale == 0 || int != i64::MIN)
        {
            return Number::from_scaled_i64(int, scale);
        }
        Number::plain(Repr::Decimal(Arc::new(value)))
    }

    /// Parses `-?digits.digits` with at most 18 digits without going
    /// through `BigDecimal`.
    fn parse_small(text: &str) -> Option<Number> {
        let (whole, fraction) = text.split_once('.')?;
        let digits = whole.trim_start_matches('-').len() + fraction.len();
        if digits > 18 || fraction.is_empty() || !fraction.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let whole_value: i64 = whole.parse().ok()?;
        let fraction_value: i64 = fraction.parse().ok()?;
        let scale = fraction.len() as u8;
        let magnitude = whole_value.abs() * 10_i64.pow(u32::from(scale)) + fraction_value;
        let unscaled = if whole.starts_with('-') {
            -magnitude
        } else {
            magnitude
        };
        Some(Number::from_scaled_i64(unscaled, scale))
    }

    pub fn from_bigint(value: BigInt) -> Number {
        match value.to_i64() {
            Some(int) => Number::plain(Repr::Int(int)),
            None => Number::plain(Repr::Decimal(Arc::new(BigDecimal::new(value, 0)))),
        }
    }

    /// Parses a number literal as JSON and Lina write it: an optional
    /// sign, digits, an optional fraction and an optional exponent. Leading
    /// `+`, surrounding whitespace, hex and `NaN` are rejected.
    pub fn parse(text: &str) -> Option<Number> {
        if !is_number_literal(text) {
            return None;
        }
        if !text.contains(['.', 'e', 'E'])
            && let Ok(int) = text.parse::<i64>()
        {
            return Some(Number::plain(Repr::Int(int)));
        }
        if let Some(small) = Number::parse_small(text) {
            return Some(small);
        }
        // Parsing takes time quadratic in the digits; text with more than
        // a number may have is no usable number, and is rejected unparsed.
        if Number::literal_digits(text) > MAX_DIGITS {
            return None;
        }
        let decimal = BigDecimal::from_str(text).ok()?;
        // `1e999999999` is valid syntax but not a usable number.
        let (_, scale) = decimal.as_bigint_and_exponent();
        if scale.unsigned_abs() > MAX_DIGITS * 100 {
            return None;
        }
        Some(Number::from_decimal(decimal))
    }

    /// Parses a number literal as [`Number::parse`] does, within the bounds
    /// of a result ([`Number::bounded`]): `None` when `text` is no number
    /// literal, an overflow when its value is beyond the bounds. Text with
    /// more than [`MAX_DIGITS`] significant digits fails before it is
    /// parsed, so this takes time linear in the text.
    pub fn parse_bounded(text: &str) -> Option<Result<Number, ArithmeticError>> {
        if !is_number_literal(text) {
            return None;
        }
        Some(
            Number::parse(text)
                .ok_or(ArithmeticError::Overflow)
                .and_then(Number::bounded),
        )
    }

    /// The significant digits of a number literal's mantissa: the digits
    /// of its unscaled value, leading zeros left out (`0.0150` has 3).
    pub fn literal_digits(text: &str) -> u64 {
        let mantissa = text.split(['e', 'E']).next().unwrap_or_default();
        let digits = mantissa.bytes().filter(u8::is_ascii_digit);
        digits.skip_while(|&digit| digit == b'0').count() as u64
    }

    /// Always false: floating point results are stored as the decimal they
    /// print as.
    pub fn is_float(&self) -> bool {
        false
    }

    pub fn is_zero(&self) -> bool {
        match self.repr() {
            Repr::Int(value) => *value == 0,
            Repr::Small { unscaled, .. } => *unscaled == 0,
            Repr::Decimal(value) => value.is_zero(),
        }
    }

    pub fn is_negative(&self) -> bool {
        match self.repr() {
            Repr::Int(value) => *value < 0,
            Repr::Small { unscaled, .. } => *unscaled < 0,
            Repr::Decimal(value) => value.is_negative(),
        }
    }

    /// True when the value has no fractional part, whatever its scale.
    pub fn is_integer(&self) -> bool {
        match self.repr() {
            Repr::Int(_) => true,
            Repr::Small { unscaled, scale } => unscaled % 10_i64.pow(u32::from(*scale)) == 0,
            Repr::Decimal(value) => {
                // `BigDecimal::is_integer` divides by `10^scale`, which takes
                // seconds for `1E-5000000`; a non-zero value with no more
                // digits than its scale has a fraction.
                let (digits, scale) = value.as_bigint_and_exponent();
                if scale <= 0 || digits.is_zero() {
                    return true;
                }
                if scale.unsigned_abs() >= value.digits() {
                    return false;
                }
                value.is_integer()
            }
        }
    }

    /// The exact decimal value.
    pub fn to_decimal(&self) -> BigDecimal {
        self.repr().big().into_owned()
    }

    /// The nearest `f64`; values beyond
    /// the `f64` range are infinite.
    pub fn to_f64(&self) -> f64 {
        match self.repr() {
            Repr::Int(value) => *value as f64,
            repr => scientific_string(&repr.big()).parse().unwrap_or(f64::NAN),
        }
    }

    /// The nearest `f32`, rounded once from the exact value; values that
    /// round beyond the `f32` range are infinite.
    pub fn to_f32(&self) -> f32 {
        match self.repr() {
            Repr::Int(value) => *value as f32,
            repr => scientific_string(&repr.big()).parse().unwrap_or(f32::NAN),
        }
    }

    /// The value as an `i64` when it is an integer in range.
    pub fn to_i64(&self) -> Option<i64> {
        match self.repr() {
            Repr::Int(value) => Some(*value),
            Repr::Small { unscaled, scale } => {
                let unit = 10_i64.pow(u32::from(*scale));
                (unscaled % unit == 0).then(|| unscaled / unit)
            }
            repr => {
                let big = repr.big();
                let value = &*big;
                let (digits, scale) = value.as_bigint_and_exponent();
                if digits.is_zero() {
                    return Some(0);
                }
                // A non-zero value with scale below -18 is at least 1E+19.
                if scale < -18 || !self.is_integer() {
                    return None;
                }
                value.to_i64()
            }
        }
    }

    /// The integral value as a big integer, or `None` when it has a
    /// fractional part or more than 100 000 digits.
    pub fn to_bigint(&self) -> Option<BigInt> {
        match self.repr() {
            Repr::Int(value) => Some(BigInt::from(*value)),
            repr => {
                let big = repr.big();
                let (digits, scale) = big.as_bigint_and_exponent();
                if digits.is_zero() {
                    return Some(BigInt::zero());
                }
                if scale < 0 {
                    if scale.unsigned_abs() > MAX_DIGITS {
                        return None;
                    }
                    return Some(digits * pow10(scale.unsigned_abs()));
                }
                let divisor = pow10(scale.unsigned_abs());
                let (quotient, remainder) = (&digits / &divisor, &digits % &divisor);
                remainder.is_zero().then_some(quotient)
            }
        }
    }

    /// The integer part, truncated towards zero, saturating at the `i64` range.
    pub fn trunc_i64_saturating(&self) -> i64 {
        match self.repr() {
            Repr::Int(value) => *value,
            repr => {
                let big = repr.big();
                let value = &*big;
                let saturated = if value.is_negative() {
                    i64::MIN
                } else {
                    i64::MAX
                };
                let (digits, scale) = value.as_bigint_and_exponent();
                if digits.is_zero() {
                    return 0;
                }
                if scale < -18 {
                    return saturated;
                }
                let truncated = value.with_scale_round(0, RoundingMode::Down);
                truncated.to_i64().unwrap_or(saturated)
            }
        }
    }

    /// The low byte of the integer part (truncated towards zero) in two's
    /// complement.
    pub fn trunc_low_byte(&self) -> u8 {
        match self.repr() {
            Repr::Int(value) => *value as u8,
            repr => {
                let big = repr.big();
                let truncated = big.with_scale_round(0, RoundingMode::Down);
                let (digits, _) = truncated.as_bigint_and_exponent();
                let bytes = digits.to_signed_bytes_le();
                bytes.first().copied().unwrap_or(0)
            }
        }
    }

    /// About how many bytes the number's digits take on the heap, which is
    /// what an operation on it costs: 0 for a number of up to 18 digits.
    pub fn heap_bytes(&self) -> u64 {
        match self.repr() {
            Repr::Int(_) | Repr::Small { .. } => 0,
            Repr::Decimal(value) => value.as_bigint_and_scale().0.bits() / 8,
        }
    }

    /// The scale: the number of digits after the decimal point, negative
    /// for trailing zeros of an exponent form.
    pub fn scale(&self) -> i64 {
        match self.repr() {
            Repr::Int(_) => 0,
            Repr::Small { scale, .. } => i64::from(*scale),
            Repr::Decimal(value) => value.as_bigint_and_scale().1,
        }
    }

    pub fn neg(&self) -> Number {
        match self.repr() {
            Repr::Int(value) => match value.checked_neg() {
                Some(value) => Number::plain(Repr::Int(value)),
                None => Number::from_decimal(-BigDecimal::from(*value)),
            },
            // The compact representation excludes i64::MIN.
            Repr::Small { unscaled, scale } => Number::plain(Repr::Small {
                unscaled: -unscaled,
                scale: *scale,
            }),
            Repr::Decimal(value) => Number::from_decimal(-(**value).clone()),
        }
    }

    pub fn abs(&self) -> Number {
        if self.is_negative() {
            self.neg()
        } else {
            self.canonical()
        }
    }

    pub fn add(&self, other: &Number) -> Result<Number, ArithmeticError> {
        if let (Some(a), Some(b)) = (self.to_i64(), other.to_i64()) {
            return Ok(match a.checked_add(b) {
                Some(sum) => Number::plain(Repr::Int(sum)),
                None => Number::from_bigint(BigInt::from(a) + BigInt::from(b)),
            });
        }
        if let Some((a, b, scale)) = self.repr().aligned(other.repr())
            && let Ok(sum) = i64::try_from(a + b)
        {
            return Ok(Number::from_scaled_i64(sum, scale));
        }
        // Aligning a huge and a tiny value would need an enormous scale.
        if self.magnitude_span(other) > MAX_DIGITS {
            return Err(ArithmeticError::Overflow);
        }
        Number::from_decimal(self.to_decimal() + other.to_decimal()).bounded()
    }

    pub fn sub(&self, other: &Number) -> Result<Number, ArithmeticError> {
        self.add(&other.neg())
    }

    pub fn mul(&self, other: &Number) -> Result<Number, ArithmeticError> {
        if let (Some(a), Some(b)) = (self.to_i64(), other.to_i64()) {
            return Ok(match a.checked_mul(b) {
                Some(product) => Number::plain(Repr::Int(product)),
                None => Number::from_bigint(BigInt::from(a) * BigInt::from(b)),
            });
        }
        if let (Some((a, sa)), Some((b, sb))) = (self.repr().compact(), other.repr().compact())
            && let Some(product) = a.checked_mul(b)
        {
            return Ok(Number::from_scaled_i64(product, sa + sb));
        }
        // A product has at least one digit fewer than its operands together.
        let digits = self.digit_count() + other.digit_count();
        if digits > MAX_DIGITS + 1 || (self.scale() + other.scale()).abs() > MAX_SCALE {
            return Err(ArithmeticError::Overflow);
        }
        // The coefficients multiply directly: `BigDecimal`'s `*` returns the
        // other operand when one is 1, so `1.5E+30 * 1.0` would keep the
        // scale of `1.5E+30` instead of the product's.
        let (a, a_scale) = self.to_decimal().into_bigint_and_exponent();
        let (b, b_scale) = other.to_decimal().into_bigint_and_exponent();
        Number::from_decimal(BigDecimal::new(a * b, a_scale + b_scale)).bounded()
    }

    /// Division to 34 significant digits rounded half to even, and an exact quotient
    /// takes the scale closest to the preferred one (dividend scale minus
    /// divisor scale). Integral operands that fit in 32 bits divide as
    /// integers, so `1e2 / 1` is `100`.
    pub fn div(&self, other: &Number) -> Result<Number, ArithmeticError> {
        if other.is_zero() {
            return Err(ArithmeticError::DivisionByZero);
        }
        let small = |number: &Number| {
            number
                .to_i64()
                .filter(|value| i32::try_from(*value).is_ok())
        };
        if let (Some(a), Some(b)) = (small(self), small(other)) {
            return Ok(Self::compact_quotient(a, b, 0));
        }
        if let (Some((a, sa)), Some((b, sb))) = (self.repr().compact(), other.repr().compact()) {
            return Ok(Self::compact_quotient(a, b, i64::from(sa) - i64::from(sb)));
        }
        if (self.scale() - other.scale()).abs() > MAX_SCALE {
            return Err(ArithmeticError::Overflow);
        }
        Number::from_decimal(divide_decimal(&self.to_decimal(), &other.to_decimal())).bounded()
    }

    /// Compute the same 34 significant digits as divide_decimal. The
    /// coefficient fits in u128. Each remainder is below 2^63, so we
    /// can bring down up to 19 decimal digits in a single division.
    fn compact_quotient(a: i64, b: i64, preferred: i64) -> Number {
        let (num, mut den) = (a.unsigned_abs(), b.unsigned_abs());
        let mut scale = preferred;
        // Powers of ten change the scale without needing long division.
        while den.is_multiple_of(10) {
            den /= 10;
            scale += 1;
        }
        let mut quotient = u128::from(num / den);
        let mut remainder = u128::from(num % den);
        let den = u128::from(den);
        while remainder != 0 {
            let digits = quotient.checked_ilog10().map_or(0, |n| n + 1);
            let places = (DIVISION_PRECISION as u32 - digits).min(19);
            if places == 0 {
                // Round half to even, including a carry into a new digit.
                if 2 * remainder > den || (2 * remainder == den && quotient % 2 == 1) {
                    quotient += 1;
                }
                break;
            }
            let factor = 10_u128.pow(places);
            remainder *= factor;
            quotient = quotient * factor + remainder / den;
            remainder %= den;
            scale += i64::from(places);
        }
        while scale > preferred && quotient.is_multiple_of(10) {
            quotient /= 10;
            scale -= 1;
        }
        let digits = if (a < 0) != (b < 0) {
            -(quotient as i128)
        } else {
            quotient as i128
        };
        if let (Ok(value), Ok(scale)) = (i64::try_from(digits), u8::try_from(scale)) {
            Number::from_scaled_i64(value, scale)
        } else {
            Number::plain(Repr::Decimal(Arc::new(BigDecimal::new(
                digits.into(),
                scale,
            ))))
        }
    }

    /// The remainder with the sign of the dividend, as `mod` computes it.
    pub fn rem(&self, other: &Number) -> Result<Number, ArithmeticError> {
        if other.is_zero() {
            return Err(ArithmeticError::DivisionByZero);
        }
        if let (Repr::Int(a), Repr::Int(b)) = (self.repr(), other.repr()) {
            return Ok(match a.checked_rem(*b) {
                Some(rem) => Number::plain(Repr::Int(rem)),
                None => Number::ZERO,
            });
        }
        if let Some((a, b, scale)) = self.repr().aligned(other.repr())
            && let Ok(remainder) = i64::try_from(a % b)
        {
            return Ok(Number::from_scaled_i64(remainder, scale));
        }
        if self.magnitude_span(other) > MAX_DIGITS {
            return Err(ArithmeticError::Overflow);
        }
        Ok(Number::from_decimal(self.to_decimal() % other.to_decimal()))
    }

    /// Raises to an integer power exactly, or to a fractional power through
    /// floating point.
    pub fn pow(&self, exponent: &Number) -> Result<Number, ArithmeticError> {
        match exponent.to_i64() {
            Some(0) => Ok(Number::ONE),
            Some(power) if power > 0 => {
                if self
                    .scale()
                    .unsigned_abs()
                    .saturating_mul(power.unsigned_abs())
                    > MAX_SCALE.unsigned_abs()
                {
                    return Err(ArithmeticError::Overflow);
                }
                let (coefficient, scale) = self.to_decimal().into_bigint_and_exponent();
                if !coefficient.is_zero() {
                    // The result has about `power × log10(coefficient)` digits
                    // and an integer part of about `power × log10(|self|)`
                    // digits. Only a result certainly over the bound is
                    // rejected here; `bounded` checks the exact one.
                    let coefficient_digits = log10_abs(&coefficient);
                    let integer_digits = coefficient_digits - scale as f64;
                    let estimate = power as f64 * coefficient_digits.max(integer_digits);
                    if estimate > (MAX_DIGITS + 1) as f64 {
                        return Err(ArithmeticError::Overflow);
                    }
                }
                let power = usize::try_from(power).map_err(|_| ArithmeticError::Overflow)?;
                let result = num_traits::pow(coefficient, power);
                Number::from_decimal(BigDecimal::new(result, scale * power as i64)).bounded()
            }
            Some(power) => {
                // A negative integer power: exact base, divided out.
                let positive = self.pow(&Number::from_i64(
                    power.checked_neg().ok_or(ArithmeticError::Overflow)?,
                ))?;
                Number::ONE.div(&positive)
            }
            None => {
                // `libm`, not the platform's `pow`: the result is the same
                // on every target and operating system.
                let value = libm::pow(self.to_f64_in_range()?, exponent.to_f64_in_range()?);
                if value.is_nan() || (self.is_zero() && value.is_infinite()) {
                    return Err(ArithmeticError::NotFinite);
                }
                // A result beyond the range of a double, or one that
                // underflows it (`10 pow -400.5`), is not given as 0.
                if !self.is_zero() && !value.is_normal() {
                    return Err(ArithmeticError::Overflow);
                }
                float_result(value)
            }
        }
    }

    /// The value as a double, for the functions computed in binary floating
    /// point. A non-zero value outside the normal range of a double (above
    /// about `1.8E+308` or below about `2.2E-308` in magnitude) is a numeric
    /// overflow rather than infinity or a rounded or zero double.
    pub fn to_f64_in_range(&self) -> Result<f64, ArithmeticError> {
        let value = self.to_f64();
        if self.is_zero() || value.is_normal() {
            Ok(value)
        } else {
            Err(ArithmeticError::Overflow)
        }
    }

    /// Returns the number if both the digit count and the integer part
    /// fit within [`MAX_DIGITS`] and the absolute scale is at most 10,000,000.
    pub fn bounded(self) -> Result<Number, ArithmeticError> {
        let digits = self.digit_count();
        let scale = self.scale();
        let integer_digits = i128::from(digits) - i128::from(scale);
        if digits > MAX_DIGITS
            || scale.unsigned_abs() > MAX_SCALE.unsigned_abs()
            || (!self.is_zero() && integer_digits > i128::from(MAX_DIGITS))
        {
            Err(ArithmeticError::Overflow)
        } else {
            Ok(self)
        }
    }

    /// Number of decimal digits in the unscaled value.
    fn digit_count(&self) -> u64 {
        match self.repr() {
            Repr::Int(value) => value
                .unsigned_abs()
                .checked_ilog10()
                .map_or(1, |d| u64::from(d) + 1),
            Repr::Small { unscaled, .. } => unscaled
                .unsigned_abs()
                .checked_ilog10()
                .map_or(1, |d| u64::from(d) + 1),
            Repr::Decimal(value) => value.digits(),
        }
    }

    /// How far apart the magnitudes of two numbers are, in decimal digits;
    /// an exact sum or remainder needs about that many digits.
    fn magnitude_span(&self, other: &Number) -> u64 {
        let high = |number: &Number| number.digit_count() as i128 - i128::from(number.scale());
        let low = |number: &Number| -i128::from(number.scale());
        let span = high(self).max(high(other)) - low(self).min(low(other));
        u64::try_from(span).unwrap_or(0)
    }

    /// Rounds to `scale` decimal places with the given mode.
    pub fn round_to_scale(&self, scale: i64, mode: RoundingMode) -> Number {
        if let Some((digits, current)) = self.repr().compact()
            && let Ok(target @ 0..=SMALL_SCALE) = u8::try_from(scale)
        {
            if target == current {
                return self.canonical();
            }
            if target < current {
                let unit = 10_i64.pow(u32::from(current - target));
                let kept = digits / unit;
                let discarded = (digits % unit).abs();
                let last = (kept.abs() % 10) as u8;
                let next = (discarded / (unit / 10)) as u8;
                let sign = if digits < 0 { Sign::Minus } else { Sign::Plus };
                let rounded = mode.round_pair(sign, (last, next), discarded % (unit / 10) == 0);
                let carry = i64::from(rounded - last) * digits.signum();
                return Number::from_scaled_i64(kept + carry, target);
            }
            if let Some(extended) = digits.checked_mul(10_i64.pow(u32::from(target - current))) {
                return Number::from_scaled_i64(extended, target);
            }
        }
        Number::from_decimal(self.to_decimal().with_scale_round(scale, mode))
    }

    /// The value with trailing fractional zeros removed, as printed.
    pub fn strip_fraction_zeros(&self) -> Number {
        match self.repr() {
            Repr::Int(_) => self.canonical(),
            Repr::Small { unscaled, scale } => {
                let (mut value, mut places) = (*unscaled, *scale);
                while places > 0 && value % 10 == 0 {
                    value /= 10;
                    places -= 1;
                }
                Number::from_scaled_i64(value, places)
            }
            repr => Number::from_decimal(strip_fraction_zeros(&repr.big())),
        }
    }

    /// Compares numerically: `1 == 1.0` and `1.20E+5 == 120000`.
    pub fn cmp_value(&self, other: &Number) -> Ordering {
        match (self.repr(), other.repr()) {
            (Repr::Int(a), Repr::Int(b)) => a.cmp(b),
            (a, b) => match a.aligned(b) {
                Some((left, right, _)) => left.cmp(&right),
                None => a.big().cmp(&b.big()),
            },
        }
    }

    /// How the number is written in JSON, as `as String`, and in most
    /// other formats. Fractional trailing zeros are dropped (`1.50` is
    /// `1.5`, `20.00` is `20`); otherwise the text is the scientific string
    /// form, so negative scales print in scientific form
    /// (`1.20E+5`) and very small values too (`1E-7`).
    pub fn to_canonical_string(&self) -> String {
        match self.repr() {
            Repr::Int(value) => value.to_string(),
            Repr::Small { .. } => self.to_string(),
            // Zero prints as `0` whatever its scale (`0E+20`, `0.00`).
            Repr::Decimal(value) if value.is_zero() => "0".to_owned(),
            Repr::Decimal(value) => scientific_string(&strip_fraction_zeros(value)),
        }
    }

    /// The value in plain notation, never scientific.
    pub fn to_plain_string(&self) -> String {
        match self.repr() {
            Repr::Int(value) => value.to_string(),
            Repr::Small { .. } => self.strip_fraction_zeros().to_scaled_plain_string(),
            Repr::Decimal(value) => plain_string(&strip_fraction_zeros(value)),
        }
    }

    /// Plain notation retaining fractional zeros, as for `formatNumber`.
    pub fn to_scaled_plain_string(&self) -> String {
        match self.repr() {
            Repr::Int(value) => value.to_string(),
            Repr::Small { unscaled, scale } => {
                let digits = unscaled.unsigned_abs();
                let sign = if *unscaled < 0 { "-" } else { "" };
                let unit = 10_u64.pow(u32::from(*scale));
                format!(
                    "{sign}{}.{:0width$}",
                    digits / unit,
                    digits % unit,
                    width = usize::from(*scale)
                )
            }
            Repr::Decimal(value) => value.to_plain_string(),
        }
    }

    /// The integral value in base `radix` (2 to 36), lowercase, with a `-`
    /// for negatives; `None` when the value has a fraction.
    pub fn to_radix_string(&self, radix: u32) -> Option<String> {
        let value = self.to_bigint()?;
        Some(value.to_str_radix(radix.clamp(2, 36)))
    }

    /// Parses an integer in base `radix` (2 to 36): an optional sign, then digits of either
    /// case. `None` for empty or invalid text.
    pub fn parse_radix(text: &str, radix: u32) -> Option<Number> {
        if !(2..=36).contains(&radix) {
            return None;
        }
        let digits = text
            .strip_prefix('-')
            .or_else(|| text.strip_prefix('+'))
            .unwrap_or(text);
        if digits.is_empty() || !digits.chars().all(|ch| ch.is_digit(radix)) {
            return None;
        }
        // Text for more decimal digits than a number may have is rejected
        // before parsing, which can take time quadratic in its length.
        let significant = digits.trim_start_matches('0').len();
        if significant as f64 * f64::from(radix).log10() > (MAX_DIGITS + 1) as f64 {
            return None;
        }
        let value = BigInt::parse_bytes(digits.as_bytes(), radix)?;
        Some(Number::from_bigint(if text.starts_with('-') {
            -value
        } else {
            value
        }))
    }
}

impl PartialEq for Number {
    fn eq(&self, other: &Number) -> bool {
        self.cmp_value(other) == Ordering::Equal
    }
}

impl Eq for Number {}

impl PartialOrd for Number {
    fn partial_cmp(&self, other: &Number) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Number {
    fn cmp(&self, other: &Number) -> Ordering {
        self.cmp_value(other)
    }
}

impl std::hash::Hash for Number {
    /// Equal numbers hash equally, whatever their scale.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        if let Some(value) = self.to_i64() {
            return value.hash(state);
        }
        // Fractional values can cross representations, e.g. 1.5 and
        // 1.50000000000000000000. Hash the same normalized pair for both.
        if let Some((mut digits, mut scale)) = self.repr().compact() {
            while digits % 10 == 0 {
                digits /= 10;
                scale -= 1;
            }
            digits.hash(state);
            i64::from(scale).hash(state);
        } else {
            let (digits, scale) = self.repr().big().normalized().into_bigint_and_exponent();
            if let Some(small) = digits.to_i64() {
                small.hash(state);
            } else {
                digits.hash(state);
            }
            scale.hash(state);
        }
    }
}

impl fmt::Debug for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Number {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.repr() {
            Repr::Int(value) => write!(f, "{value}"),
            Repr::Small { unscaled, scale } => {
                let mut digits = unscaled.unsigned_abs();
                let mut width = *scale;
                if digits == 0 {
                    return f.write_str("0");
                }
                // Values below 1E-6 print in scientific notation.
                if width > 6 && digits < 10_u64.pow(u32::from(width - 6)) {
                    return f.write_str(&scientific_string(&strip_fraction_zeros(
                        &self.repr().big(),
                    )));
                }
                while width > 0 && digits.is_multiple_of(10) {
                    digits /= 10;
                    width -= 1;
                }
                if *unscaled < 0 {
                    f.write_str("-")?;
                }
                if width == 0 {
                    return write!(f, "{digits}");
                }
                let unit = 10_u64.pow(u32::from(width));
                write!(
                    f,
                    "{}.{:0width$}",
                    digits / unit,
                    digits % unit,
                    width = usize::from(width)
                )
            }
            Repr::Decimal(_) => f.write_str(&self.to_canonical_string()),
        }
    }
}

impl From<i64> for Number {
    fn from(value: i64) -> Number {
        Number::from_i64(value)
    }
}

impl From<i32> for Number {
    fn from(value: i32) -> Number {
        Number::from_i64(i64::from(value))
    }
}

impl From<usize> for Number {
    fn from(value: usize) -> Number {
        Number::from_usize(value)
    }
}

impl From<BigDecimal> for Number {
    fn from(value: BigDecimal) -> Number {
        Number::from_decimal(value)
    }
}

fn float_result(value: f64) -> Result<Number, ArithmeticError> {
    Number::from_f64(value).ok_or(ArithmeticError::NotFinite)
}

/// `log10(|value|)` of a non-zero integer, to a double's precision.
fn log10_abs(value: &BigInt) -> f64 {
    let magnitude = value.magnitude();
    let bits = magnitude.bits();
    if bits <= 1000 {
        return libm::log10(magnitude.to_f64().unwrap_or(f64::INFINITY));
    }
    let shift = bits - 64;
    let top = (magnitude >> shift).to_f64().unwrap_or(f64::INFINITY);
    libm::log10(top) + shift as f64 * std::f64::consts::LOG10_2
}

/// The shortest decimal that round-trips to a finite value.
fn float_to_decimal(value: f64) -> BigDecimal {
    BigDecimal::from_str(&shortest_double_text(value)).unwrap_or_default()
}

/// The text of a finite `f64`: the shortest digits that
/// round-trip, in plain form (`100.0`, `0.001`) from 10^-3 up to 10^7 and in
/// scientific form (`1.0E16`, `6.123233995736766E-17`) otherwise.
pub fn shortest_double_text(value: f64) -> String {
    if value == 0.0 {
        return if value.is_sign_negative() {
            "-0.0".to_owned()
        } else {
            "0.0".to_owned()
        };
    }
    if (1e-3..1e7).contains(&value.abs()) {
        let text = format!("{value}");
        if text.contains('.') {
            text
        } else {
            format!("{text}.0")
        }
    } else {
        let text = format!("{value:e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        if mantissa.contains('.') {
            format!("{mantissa}E{exponent}")
        } else {
            format!("{mantissa}.0E{exponent}")
        }
    }
}

/// Division to [`DIVISION_PRECISION`] significant digits, rounding half to
/// even, with the result's trailing zeros stripped down to the preferred
/// scale.
fn divide_decimal(dividend: &BigDecimal, divisor: &BigDecimal) -> BigDecimal {
    let (a, a_scale) = dividend.as_bigint_and_exponent();
    let (b, b_scale) = divisor.as_bigint_and_exponent();
    let preferred = a_scale - b_scale;
    if a.is_zero() {
        return BigDecimal::new(BigInt::zero(), preferred.clamp(-MAX_SCALE, MAX_SCALE));
    }
    let negative = (a.sign() == Sign::Minus) != (b.sign() == Sign::Minus);
    let (a, b) = (a.abs(), b.abs());
    let precision = DIVISION_PRECISION as i64;
    // Scale the dividend so the integer quotient has more than `precision`
    // digits; the dropped digits and the remainder decide the rounding.
    let difference = decimal_digits(&a) as i64 - decimal_digits(&b) as i64;
    let shift = (precision + 1 - difference).max(0);
    let numerator = &a * pow10(shift as u64);
    let (quotient, remainder) = (&numerator / &b, &numerator % &b);
    let mut scale = preferred + shift;
    let drop = (decimal_digits(&quotient) as i64 - precision).max(0) as u64;
    let unit = pow10(drop);
    let (kept, dropped) = (&quotient / &unit, &quotient % &unit);
    let twice = &dropped * 2u32;
    let round_up = match twice.cmp(&unit) {
        _ if drop == 0 => false,
        Ordering::Greater => true,
        Ordering::Less => false,
        Ordering::Equal => !remainder.is_zero() || kept.bit(0),
    };
    let mut quotient = if round_up { kept + 1u32 } else { kept };
    scale -= drop as i64;
    if decimal_digits(&quotient) as i64 > precision {
        quotient /= 10u32;
        scale -= 1;
    }
    // Strip trailing zeros down to the preferred scale.
    let ten = BigInt::from(10);
    while scale > preferred {
        let (next, rest) = (&quotient / &ten, &quotient % &ten);
        if !rest.is_zero() {
            break;
        }
        quotient = next;
        scale -= 1;
    }
    if negative {
        quotient = -quotient;
    }
    BigDecimal::new(quotient, scale)
}

fn pow10(exponent: u64) -> BigInt {
    num_traits::pow(BigInt::from(10), exponent as usize)
}

/// Number of decimal digits of a non-negative integer.
fn decimal_digits(value: &BigInt) -> u64 {
    if value.is_zero() {
        return 1;
    }
    let bits = value.bits();
    let estimate = ((bits - 1) as f64 * std::f64::consts::LOG10_2) as u64 + 1;
    if value.abs() >= pow10(estimate) {
        estimate + 1
    } else {
        estimate
    }
}

/// Removes trailing zeros from the fraction without making the scale negative.
fn strip_fraction_zeros(value: &BigDecimal) -> BigDecimal {
    let (digits, scale) = value.as_bigint_and_exponent();
    if scale <= 0 {
        return value.clone();
    }
    if digits.is_zero() {
        return BigDecimal::from(0);
    }
    let ten = BigInt::from(10);
    let mut digits = digits;
    let mut scale = scale;
    // A few zeros, one division each, as most numbers have.
    for _ in 0..8 {
        if scale == 0 {
            return BigDecimal::new(digits, scale);
        }
        let (quotient, remainder) = (&digits / &ten, &digits % &ten);
        if !remainder.is_zero() {
            return BigDecimal::new(digits, scale);
        }
        digits = quotient;
        scale -= 1;
    }
    // More of them: a division per zero would take time quadratic in the
    // length (`1.` and 40,000 zeros took half a second), so they are
    // counted on the decimal digits and divided off at once.
    let text = digits.magnitude().to_str_radix(10);
    let zeros = text
        .bytes()
        .rev()
        .take_while(|digit| *digit == b'0')
        .count();
    let zeros = zeros.min(usize::try_from(scale).unwrap_or(usize::MAX));
    if zeros > 0 {
        digits /= ten.pow(u32::try_from(zeros).unwrap_or(u32::MAX));
        scale -= zeros as i64;
    }
    BigDecimal::new(digits, scale)
}

/// The scientific string form: plain digits, or exponent notation when
/// the scale is negative or the adjusted exponent is below -6.
fn scientific_string(value: &BigDecimal) -> String {
    let (digits, scale) = value.as_bigint_and_exponent();
    let negative = digits.sign() == Sign::Minus;
    let coefficient = digits.abs().to_string();
    let adjusted = -scale + (coefficient.len() as i64 - 1);
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if scale >= 0 && adjusted >= -6 {
        out.push_str(&plain_digits(&coefficient, scale));
    } else {
        out.push_str(&coefficient[..1]);
        if coefficient.len() > 1 {
            out.push('.');
            out.push_str(&coefficient[1..]);
        }
        out.push('E');
        if adjusted >= 0 {
            out.push('+');
        }
        out.push_str(&adjusted.to_string());
    }
    out
}

/// The plain string form, without an exponent.
fn plain_string(value: &BigDecimal) -> String {
    let (digits, scale) = value.as_bigint_and_exponent();
    let negative = digits.sign() == Sign::Minus;
    let coefficient = digits.abs().to_string();
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if scale <= 0 {
        out.push_str(&coefficient);
        if coefficient != "0" {
            out.extend(std::iter::repeat_n('0', scale.unsigned_abs() as usize));
        }
    } else {
        out.push_str(&plain_digits(&coefficient, scale));
    }
    out
}

fn plain_digits(coefficient: &str, scale: i64) -> String {
    if scale == 0 {
        return coefficient.to_owned();
    }
    let scale = scale as usize;
    if coefficient.len() > scale {
        let split = coefficient.len() - scale;
        format!("{}.{}", &coefficient[..split], &coefficient[split..])
    } else {
        format!("0.{}{}", "0".repeat(scale - coefficient.len()), coefficient)
    }
}

fn is_number_literal(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut index = 0;
    if bytes.first() == Some(&b'-') {
        index += 1;
    }
    let start = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    let mut digits = index - start;
    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        let fraction_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        digits += index - fraction_start;
    }
    if digits == 0 {
        return false;
    }
    if index < bytes.len() && matches!(bytes[index], b'e' | b'E') {
        index += 1;
        if index < bytes.len() && matches!(bytes[index], b'+' | b'-') {
            index += 1;
        }
        let exponent_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        if index == exponent_start {
            return false;
        }
    }
    index == bytes.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(text: &str) -> Number {
        Number::parse(text).unwrap_or_else(|| panic!("{text} should parse"))
    }

    fn f(value: f64) -> Number {
        Number::from_f64(value).unwrap()
    }

    #[test]
    fn strips_long_runs_of_fraction_zeros_quickly() {
        for (text, canonical) in [
            ("1.5000000000", "1.5"),
            ("120.000000000000000000000000000000", "120"),
            (
                "-0.000000000000000000000000000000000000001000000000000",
                "-1E-39",
            ),
            (
                "100000000000000000000000000000.00000000000000000000",
                "100000000000000000000000000000",
            ),
            ("1.25E+40", "1.25E+40"),
        ] {
            assert_eq!(n(text).to_canonical_string(), canonical, "{text}");
        }
        let long = format!("1.{}1{}", "0".repeat(1_000), "0".repeat(40_000));
        let started = std::time::Instant::now();
        let canonical = n(&long).to_canonical_string();
        assert!(canonical == format!("1.{}1", "0".repeat(1_000)));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// A fractional power is computed by `libm`, so every target and
    /// operating system gives the same last digit.
    #[test]
    fn fractional_powers_are_the_same_on_every_target() {
        for (base, exponent) in [("2", "1.5"), ("2", "-2.5"), ("10", "0.3"), ("7.5", "3.25")] {
            let expected = libm::pow(n(base).to_f64(), n(exponent).to_f64());
            assert_eq!(
                n(base).pow(&n(exponent)),
                Ok(f(expected)),
                "{base} pow {exponent}"
            );
        }
        assert_eq!(
            n("2").pow(&n("1.5")).unwrap().to_canonical_string(),
            "2.82842712474619"
        );
    }

    /// The same text through `BigDecimal`, as numbers were stored before
    /// small decimals got their own representation.
    fn big(text: &str) -> Number {
        Number::plain(Repr::Decimal(Arc::new(BigDecimal::from_str(text).unwrap())))
    }

    #[test]
    fn compact_numbers_match_arbitrary_precision_at_scale_boundaries() {
        let mut values = Vec::new();
        for digits in [i64::MIN, i64::MIN + 1, -1200, -1, 0, 1, 10, 12345, i64::MAX] {
            for scale in [0, 1, 2, 6, 7, 18, 19] {
                let value = Number::from_scaled_i64(digits, scale);
                let reference = BigDecimal::new(BigInt::from(digits), i64::from(scale));
                assert_eq!(value.scale(), i64::from(scale));
                assert_eq!(value.to_decimal(), reference);
                assert_eq!(value.neg().to_decimal(), -reference.clone());
                let big = Number::plain(Repr::Decimal(Arc::new(reference.clone())));
                assert_eq!(value.to_string(), big.to_canonical_string());
                values.push((value, reference));
            }
        }
        for (left, a) in &values {
            for (right, b) in &values {
                assert_eq!(left.cmp_value(right), a.cmp(b), "{left} vs {right}");
            }
        }
    }

    #[test]
    fn compact_operations_keep_big_decimal_values_and_scales() {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let hash = |v: &Number| {
            let mut h = DefaultHasher::new();
            v.hash(&mut h);
            h.finish()
        };
        let decimal = |v: &Number| Number::plain(Repr::Decimal(Arc::new(v.to_decimal())));
        let same = |v: Number, expected: Number| {
            assert_eq!(v, expected);
            assert_eq!(v.scale(), expected.scale(), "{v} and {expected}");
            assert!(v.source_text().is_none());
        };
        let values = [
            i64::MIN,
            i64::MIN + 1,
            -9995,
            -250,
            -7,
            -1,
            0,
            1,
            2,
            3,
            5,
            15,
            25,
            99,
            100,
            1000,
            i64::MAX,
        ]
        .into_iter()
        .flat_map(|v| [0, 1, 2, 6, 18].map(|s| Number::from_scaled_i64(v, s)))
        .collect::<Vec<_>>();
        for a in &values {
            let aa = decimal(a);
            assert_eq!(hash(a), hash(&aa));
            assert_eq!(a.to_i64(), aa.to_i64());
            same(a.strip_fraction_zeros(), aa.strip_fraction_zeros());
            for scale in [-1, 0, 1, 2, 5, 18, 19] {
                for mode in [
                    RoundingMode::Up,
                    RoundingMode::Down,
                    RoundingMode::Floor,
                    RoundingMode::Ceiling,
                    RoundingMode::HalfUp,
                    RoundingMode::HalfDown,
                    RoundingMode::HalfEven,
                ] {
                    same(
                        a.round_to_scale(scale, mode),
                        aa.round_to_scale(scale, mode),
                    );
                }
            }
            for b in &values {
                let bb = decimal(b);
                same(a.add(b).unwrap(), aa.add(&bb).unwrap());
                same(a.sub(b).unwrap(), aa.sub(&bb).unwrap());
                same(a.mul(b).unwrap(), aa.mul(&bb).unwrap());
                if !b.is_zero() {
                    same(a.rem(b).unwrap(), aa.rem(&bb).unwrap());
                    let small = |n: &Number| n.to_i64().and_then(|v| i32::try_from(v).ok());
                    let expected = if let (Some(x), Some(y)) = (small(a), small(b)) {
                        divide_decimal(&x.into(), &y.into())
                    } else {
                        divide_decimal(&a.to_decimal(), &b.to_decimal())
                    };
                    same(a.div(b).unwrap(), Number::from_decimal(expected));
                }
            }
        }
        assert_eq!(hash(&n("1.50")), hash(&n("1.50000000000000000000")));
    }

    #[test]
    fn small_decimals_behave_like_big_ones() {
        let texts = [
            "12.50",
            "-0.05",
            "0.0000001",
            "-0.0000012",
            "1.000",
            "-0.0",
            "0.10",
            "123456789012345.678",
            "-99999999999999999.0",
            "0.000001",
        ];
        for text in texts {
            let small = n(text);
            assert!(matches!(small.repr(), Repr::Small { .. }), "{text}");
            let big = big(text);
            assert_eq!(
                small.to_canonical_string(),
                big.to_canonical_string(),
                "{text}"
            );
            assert_eq!(small.to_plain_string(), big.to_plain_string(), "{text}");
            assert_eq!(
                small.to_scaled_plain_string(),
                big.to_decimal().to_plain_string(),
                "{text}"
            );
            assert_eq!(small.scale(), big.scale(), "{text}");
            assert_eq!(small.is_integer(), big.is_integer(), "{text}");
            assert_eq!(small.is_zero(), big.is_zero(), "{text}");
            assert_eq!(small.is_negative(), big.is_negative(), "{text}");
            assert_eq!(small.to_i64(), big.to_i64(), "{text}");
            assert_eq!(small.to_f64(), big.to_f64(), "{text}");
            assert_eq!(small.digit_count(), big.digit_count(), "{text}");
            assert_eq!(
                small.neg().to_canonical_string(),
                big.neg().to_canonical_string(),
                "{text}"
            );
            assert_eq!(
                small.add(&n("0.25")).unwrap().to_canonical_string(),
                big.add(&n("0.25")).unwrap().to_canonical_string(),
                "{text}"
            );
            assert_eq!(small, big, "{text}");
            for other in texts {
                assert_eq!(small.cmp(&n(other)), big.cmp(&super::tests::big(other)));
            }
        }
        assert_eq!(n("1.5"), n("1.50"));
        assert!(n("1.5") < n("1.51"));
        // Too many digits for 64 bits, or an exponent: big decimals.
        assert!(matches!(
            n("1234567890.1234567890").repr(),
            Repr::Decimal(_)
        ));
        assert!(matches!(n("1.5e3").repr(), Repr::Decimal(_)));
    }

    #[test]
    fn prints_numbers() {
        for (input, expected) in [
            ("1.50", "1.5"),
            ("100", "100"),
            ("1.0", "1"),
            ("20.00", "20"),
            ("1e30", "1E+30"),
            ("1.5e3", "1.5E+3"),
            ("0.000001", "0.000001"),
            ("0.0000001", "1E-7"),
            ("1.0E-7", "1E-7"),
            ("0.00000012300", "1.23E-7"),
            ("123.4500", "123.45"),
            ("1.20E+5", "1.20E+5"),
            ("0.10E3", "1.0E+2"),
            ("-0", "0"),
            ("-0.0", "0"),
            ("-1.50", "-1.5"),
            ("12345678901234567890123", "12345678901234567890123"),
            ("98765432109.87654321", "98765432109.87654321"),
            ("5E-1", "0.5"),
        ] {
            assert_eq!(n(input).to_canonical_string(), expected, "{input}");
        }
    }

    #[test]
    fn arithmetic_follows_bigdecimal() {
        assert_eq!(
            n("1.23E+5").add(&n("0")).unwrap().to_canonical_string(),
            "123000"
        );
        assert_eq!(
            n("12345678901234567890123")
                .add(&n("1"))
                .unwrap()
                .to_canonical_string(),
            "12345678901234567890124"
        );
        assert_eq!(
            n("0.1").add(&n("0.2")).unwrap().to_canonical_string(),
            "0.3"
        );
        assert_eq!(
            n("1e30").mul(&n("3")).unwrap().to_canonical_string(),
            "3E+30"
        );
        assert_eq!(n("0.5").mul(&n("2")).unwrap().to_canonical_string(), "1");
        assert_eq!(
            n("1E-7").mul(&n("1")).unwrap().to_canonical_string(),
            "1E-7"
        );
        assert_eq!(
            n("1").div(&n("3")).unwrap().to_canonical_string(),
            "0.3333333333333333333333333333333333"
        );
        assert_eq!(
            n("2").div(&n("3")).unwrap().to_canonical_string(),
            "0.6666666666666666666666666666666667"
        );
        assert_eq!(
            n("100").div(&n("7.0")).unwrap().to_canonical_string(),
            "14.28571428571428571428571428571429"
        );
        assert_eq!(n("10").div(&n("4")).unwrap().to_canonical_string(), "2.5");
        assert_eq!(n("1E2").div(&n("1")).unwrap().to_canonical_string(), "100");
        assert_eq!(n("1E2").div(&n("2")).unwrap().to_canonical_string(), "50");
        assert_eq!(n("3").div(&n("1E2")).unwrap().to_canonical_string(), "0.03");
        assert_eq!(n("7").rem(&n("3")).unwrap().to_canonical_string(), "1");
        assert_eq!(n("-7").rem(&n("3")).unwrap().to_canonical_string(), "-1");
        assert_eq!(n("7.5").rem(&n("2")).unwrap().to_canonical_string(), "1.5");
        assert_eq!(
            n("2").pow(&n("100")).unwrap().to_canonical_string(),
            "1267650600228229401496703205376"
        );
        assert_eq!(n("1").div(&n("0")), Err(ArithmeticError::DivisionByZero));
        assert_eq!(
            n("10").pow(&n("1000000000")),
            Err(ArithmeticError::Overflow)
        );
    }

    #[test]
    fn results_are_bounded_by_their_digits_and_scale() {
        let digits = |number: Number| number.to_plain_string().trim_start_matches('-').len();
        // `pow` computes results up to 100,000 digits.
        assert_eq!(digits(n("10").pow(&n("50001")).unwrap()), 50_002);
        assert_eq!(digits(n("10").pow(&n("99999")).unwrap()), 100_000);
        assert_eq!(digits(n("2").pow(&n("300000")).unwrap()), 90_309);
        assert!(n("7").pow(&n("100000")).is_ok());
        assert!(n("1E+40000").pow(&n("2")).is_ok());
        assert_eq!(n("10").pow(&n("100000")), Err(ArithmeticError::Overflow));
        assert_eq!(n("1E+60000").pow(&n("2")), Err(ArithmeticError::Overflow));
        assert_eq!(n("0.5").pow(&n("1000000")), Err(ArithmeticError::Overflow));
        assert_eq!(n("1").pow(&n("1000000000000")).unwrap(), n("1"));
        assert_eq!(n("0").pow(&n("0")).unwrap(), n("1"));
        // A magnitude written with an exponent counts its zeros.
        assert!(n("1E+99998").mul(&n("9")).is_ok());
        assert!(n("1E+99999").add(&n("1")).is_ok());
        assert_eq!(n("1E+99999").mul(&n("10")), Err(ArithmeticError::Overflow));
        assert_eq!(
            n("1E+60000").mul(&n("1E+60000")),
            Err(ArithmeticError::Overflow)
        );
        assert_eq!(n("1E+100000").bounded(), Err(ArithmeticError::Overflow));
        // `/` checks the scale as `*` does.
        assert_eq!(
            n("1E-9999999")
                .mul(&n("0.1"))
                .unwrap()
                .to_canonical_string(),
            "1E-10000000"
        );
        assert_eq!(
            n("1E-9999999").mul(&n("0.001")),
            Err(ArithmeticError::Overflow)
        );
        assert_eq!(
            n("1E-9999999").div(&n("1000")),
            Err(ArithmeticError::Overflow)
        );
        assert_eq!(n("1E-9999990").div(&n("7")), Err(ArithmeticError::Overflow));
    }

    #[test]
    fn products_keep_their_scale_with_a_factor_of_one() {
        let product = |a: &str, b: &str| n(a).mul(&n(b)).unwrap();
        assert_eq!(product("1.5E+30", "1.0").to_canonical_string(), "1.50E+30");
        assert_eq!(product("1.0", "1.5E+30").to_canonical_string(), "1.50E+30");
        assert_eq!(product("1E+30", "1.000").to_canonical_string(), "1.000E+30");
        assert_eq!(
            product("1.5E+30", "-1.0").to_canonical_string(),
            "-1.50E+30"
        );
        assert_eq!(n("1.0").pow(&n("2")).unwrap().scale(), 2);
        assert_eq!(n("1.5").pow(&n("2")).unwrap().to_canonical_string(), "2.25");
    }

    #[test]
    fn fractional_powers_stay_in_the_range_of_a_double() {
        let power = |a: &str, b: &str| n(a).pow(&n(b));
        assert_eq!(power("4", "-0.5").unwrap(), n("0.5"));
        assert_eq!(power("9", "0.5").unwrap(), n("3"));
        assert_eq!(power("1E+400", "0.5"), Err(ArithmeticError::Overflow));
        assert_eq!(power("1E-400", "0.5"), Err(ArithmeticError::Overflow));
        assert_eq!(power("10", "400.5"), Err(ArithmeticError::Overflow));
        assert_eq!(power("10", "-400.5"), Err(ArithmeticError::Overflow));
        assert_eq!(power("-8", "0.5"), Err(ArithmeticError::NotFinite));
        assert_eq!(power("0", "-0.5"), Err(ArithmeticError::NotFinite));
        assert_eq!(power("0", "0.5").unwrap(), n("0"));
        assert_eq!(n("1E+308").to_f64_in_range(), Ok(1e308));
        assert_eq!(
            n("1E+309").to_f64_in_range(),
            Err(ArithmeticError::Overflow)
        );
        assert_eq!(
            n("1E-310").to_f64_in_range(),
            Err(ArithmeticError::Overflow)
        );
        assert_eq!(n("0E-400").to_f64_in_range(), Ok(0.0));
    }

    #[test]
    fn integral_operands_use_integer_paths() {
        let product = |a: &str, b: &str| n(a).mul(&n(b)).unwrap().to_canonical_string();
        let sum = |a: &str, b: &str| n(a).add(&n(b)).unwrap().to_canonical_string();
        let quotient = |a: &str, b: &str| n(a).div(&n(b)).unwrap().to_canonical_string();
        assert_eq!(product("1e2", "1"), "100");
        assert_eq!(product("2e3", "2"), "4000");
        assert_eq!(product("1e3", "2.0"), "2000");
        assert_eq!(product("1e2", "1.5"), "1.5E+2");
        assert_eq!(product("1.0E+20", "1"), "1.0E+20");
        assert_eq!(product("1E+19", "1"), "1E+19");
        assert_eq!(product("1E+18", "1"), "1000000000000000000");
        assert_eq!(sum("1e2", "1e2"), "200");
        assert_eq!(sum("1e19", "1e19"), "2E+19");
        assert_eq!(sum("1.0E+20", "0"), "100000000000000000000");
        assert_eq!(quotient("1e9", "1"), "1000000000");
        assert_eq!(quotient("1e10", "1"), "1E+10");
        assert_eq!(quotient("1E+18", "1"), "1E+18");
        assert_eq!(quotient("120", "1.2"), "1.0E+2");
        assert_eq!(quotient("1200", "1.2"), "1.00E+3");
        assert_eq!(quotient("6", "0.2"), "3E+1");
        assert_eq!(quotient("1e2", "0.5"), "2E+2");
        assert_eq!(quotient("1E20", "3"), "33333333333333333333.33333333333333");
        assert_eq!(quotient("1e2", "3"), "33.33333333333333333333333333333333");
        assert_eq!(quotient("100.00", "10"), "10");
    }

    #[test]
    fn floats_become_shortest_decimals() {
        assert_eq!(f(2f64.sqrt()).to_canonical_string(), "1.4142135623730951");
        assert_eq!(f(3.0).to_canonical_string(), "3");
        assert_eq!(f(1e16).to_canonical_string(), "1.0E+16");
        assert_eq!(
            f(1.633123935319537e16).to_canonical_string(),
            "1.633123935319537E+16"
        );
        assert_eq!(
            f(6.123233995736766e-17).to_canonical_string(),
            "6.123233995736766E-17"
        );
        assert_eq!(f(1e-6).to_canonical_string(), "0.000001");
        assert_eq!(
            f(9.999999999833334e-6).to_canonical_string(),
            "0.000009999999999833334"
        );
        let root = f(2f64.sqrt());
        assert_eq!(
            root.mul(&n("2")).unwrap().to_canonical_string(),
            "2.8284271247461902"
        );
        assert_eq!(
            f(10f64.sqrt())
                .mul(&f(10f64.sqrt()))
                .unwrap()
                .to_canonical_string(),
            "10.00000000000000106253229165602025"
        );
        assert_eq!(shortest_double_text(100.0), "100.0");
        assert_eq!(shortest_double_text(1e7), "1.0E7");
        assert_eq!(shortest_double_text(0.001), "0.001");
        assert_eq!(shortest_double_text(1e-4), "1.0E-4");
    }

    #[test]
    fn radix_conversions() {
        assert_eq!(n("255").to_radix_string(16).unwrap(), "ff");
        assert_eq!(n("-255").to_radix_string(16).unwrap(), "-ff");
        assert_eq!(n("1e3").to_radix_string(16).unwrap(), "3e8");
        assert!(n("10.5").to_radix_string(16).is_none());
        assert_eq!(
            Number::parse_radix("+1a", 16)
                .unwrap()
                .to_canonical_string(),
            "26"
        );
        assert_eq!(
            Number::parse_radix("ffffffffffffffffffffffff", 16)
                .unwrap()
                .to_canonical_string(),
            "79228162514264337593543950335"
        );
        assert!(Number::parse_radix("", 16).is_none());
        assert!(Number::parse_radix("12g4", 16).is_none());
        assert!(Number::parse_radix("-", 16).is_none());
    }

    #[test]
    fn huge_values_do_not_explode() {
        let huge = n("1e1000000");
        assert_eq!(huge.to_i64(), None);
        assert_eq!(huge.trunc_i64_saturating(), i64::MAX);
        assert_eq!(huge.add(&n("0.5")), Err(ArithmeticError::Overflow));
        assert!(huge.to_f64().is_infinite());
    }

    #[test]
    fn compares_numerically() {
        assert_eq!(n("1"), n("1.0"));
        assert_eq!(n("1.20E+5"), n("120000"));
        assert!(n("2") > n("1.99"));
        assert!(Number::from_f64(0.5).unwrap() == n("0.5"));
    }

    #[test]
    fn rejects_non_literals() {
        for text in ["", "-", "+1", " 1", "0x1F", "1e", "NaN", "1.2.3", "."] {
            assert!(Number::parse(text).is_none(), "{text}");
        }
    }

    /// Found by the `runtime` fuzzer: `"3.2E-5334422" + 1` spent seconds
    /// in `BigDecimal::is_integer`, which divides by `10^scale`, ignoring
    /// the run's timeout (seed `tiny-number-arithmetic`).
    #[test]
    fn tells_tiny_numbers_from_integers_quickly() {
        let started = std::time::Instant::now();
        let tiny = n("3.2E-5334422");
        assert!(!tiny.is_integer());
        assert_eq!(tiny.to_i64(), None);
        assert_eq!(tiny.add(&n("1")), Err(ArithmeticError::Overflow));
        assert!(n("1.20E+1").is_integer());
        assert!(n("12.00").is_integer());
        assert!(!n("12.5").is_integer());
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
    }
}
