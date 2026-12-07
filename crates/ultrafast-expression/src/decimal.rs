//! `java.math.BigDecimal` semantics (unscaled `BigInt` + scale) used by SpEL arithmetic.

use std::cmp::Ordering;
use std::fmt;

use num_bigint::{BigInt, Sign};
use num_integer::Integer;
use num_traits::{One, Signed, ToPrimitive, Zero};

/// Spring/Java: `java.math.BigDecimal`. Equality is Java `equals` (value **and** scale);
/// use [`BigDecimal::compare`] for numeric comparison (`compareTo`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BigDecimal {
    unscaled: BigInt,
    scale: i32,
}

fn pow10(n: u32) -> BigInt {
    num_traits::pow(BigInt::from(10u8), n as usize)
}

impl BigDecimal {
    /// `unscaledValue * 10^-scale`.
    pub fn new(unscaled: BigInt, scale: i32) -> Self {
        BigDecimal { unscaled, scale }
    }

    /// Java: `BigDecimal.valueOf(long)`.
    pub fn from_i64(v: i64) -> Self {
        BigDecimal::new(BigInt::from(v), 0)
    }

    /// Java: `new BigDecimal(BigInteger)`.
    pub fn from_bigint(v: BigInt) -> Self {
        BigDecimal::new(v, 0)
    }

    /// Java: `new BigDecimal(Double.toString(d))` (what Spring's `NumberUtils` does).
    pub fn from_f64(d: f64) -> Option<Self> {
        if !d.is_finite() {
            return None;
        }
        Self::parse(&crate::value::java_double(d))
    }

    /// Java: `new BigDecimal(String)`.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim();
        let (neg, body) = match s.as_bytes().first()? {
            b'-' => (true, &s[1..]),
            b'+' => (false, &s[1..]),
            _ => (false, s),
        };
        let (mantissa, exp) = match body.find(['e', 'E']) {
            Some(i) => (&body[..i], body[i + 1..].parse::<i64>().ok()?),
            None => (body, 0),
        };
        let (int_part, frac_part) = match mantissa.split_once('.') {
            Some((a, b)) => (a, b),
            None => (mantissa, ""),
        };
        if int_part.is_empty() && frac_part.is_empty() {
            return None;
        }
        if !int_part
            .bytes()
            .chain(frac_part.bytes())
            .all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let digits = format!("{int_part}{frac_part}");
        let mut unscaled: BigInt = digits.parse().ok()?;
        if neg {
            unscaled = -unscaled;
        }
        let scale = i64::try_from(frac_part.len()).ok()? - exp;
        let scale = i32::try_from(scale).ok()?;
        Some(BigDecimal::new(unscaled, scale))
    }

    /// Java: `unscaledValue()`.
    pub fn unscaled(&self) -> &BigInt {
        &self.unscaled
    }

    /// Java: `scale()`.
    pub fn scale(&self) -> i32 {
        self.scale
    }

    /// Java: `signum() == 0`.
    pub fn is_zero(&self) -> bool {
        self.unscaled.is_zero()
    }

    fn aligned(&self, other: &BigDecimal) -> (BigInt, BigInt, i32) {
        let scale = self.scale.max(other.scale);
        (self.upscale(scale), other.upscale(scale), scale)
    }

    fn upscale(&self, scale: i32) -> BigInt {
        let diff = (scale as i64 - self.scale as i64) as u32;
        &self.unscaled * pow10(diff)
    }

    /// Java: `add`.
    pub fn add(&self, o: &BigDecimal) -> BigDecimal {
        let (a, b, s) = self.aligned(o);
        BigDecimal::new(a + b, s)
    }

    /// Java: `subtract`.
    pub fn sub(&self, o: &BigDecimal) -> BigDecimal {
        let (a, b, s) = self.aligned(o);
        BigDecimal::new(a - b, s)
    }

    /// Java: `multiply`.
    pub fn mul(&self, o: &BigDecimal) -> BigDecimal {
        BigDecimal::new(
            &self.unscaled * &o.unscaled,
            self.scale.saturating_add(o.scale),
        )
    }

    /// Java: `negate`.
    pub fn neg(&self) -> BigDecimal {
        BigDecimal::new(-&self.unscaled, self.scale)
    }

    /// Java: `compareTo`.
    pub fn compare(&self, o: &BigDecimal) -> Ordering {
        let (a, b, _) = self.aligned(o);
        a.cmp(&b)
    }

    /// Java: `divide(divisor, scale, RoundingMode.HALF_EVEN)`; `None` on division by zero.
    pub fn div_half_even(&self, o: &BigDecimal, scale: i32) -> Option<BigDecimal> {
        if o.unscaled.is_zero() {
            return None;
        }
        let e = o.scale as i64 - self.scale as i64 + scale as i64;
        let (num, den) = if e >= 0 {
            (
                &self.unscaled * pow10(u32::try_from(e).ok()?),
                o.unscaled.clone(),
            )
        } else {
            (
                self.unscaled.clone(),
                &o.unscaled * pow10(u32::try_from(-e).ok()?),
            )
        };
        let (mut q, r) = num.div_rem(&den);
        if !r.is_zero() {
            let positive = (num.sign() == Sign::Minus) == (den.sign() == Sign::Minus);
            let step = if positive {
                BigInt::one()
            } else {
                -BigInt::one()
            };
            let twice = r.abs() * 2u8;
            match twice.cmp(&den.abs()) {
                Ordering::Greater => q += step,
                Ordering::Equal if q.is_odd() => q += step,
                _ => {}
            }
        }
        Some(BigDecimal::new(q, scale))
    }

    /// Java: `remainder`; `None` on division by zero.
    pub fn rem(&self, o: &BigDecimal) -> Option<BigDecimal> {
        if o.unscaled.is_zero() {
            return None;
        }
        let (a, b, s) = self.aligned(o);
        Some(BigDecimal::new(a % b, s))
    }

    /// Java: `pow(n)` for `n >= 0`.
    pub fn pow(&self, n: u32) -> BigDecimal {
        BigDecimal::new(
            num_traits::pow(self.unscaled.clone(), n as usize),
            self.scale.saturating_mul(n as i32),
        )
    }

    /// Java: `toBigInteger` (truncates the fraction).
    pub fn to_bigint(&self) -> BigInt {
        if self.scale <= 0 {
            &self.unscaled * pow10(self.scale.unsigned_abs())
        } else {
            &self.unscaled / pow10(self.scale as u32)
        }
    }

    /// Java: `doubleValue`.
    pub fn to_f64(&self) -> f64 {
        self.to_string().parse().unwrap_or(f64::NAN)
    }

    /// Java: `longValue` (low 64 bits, like Java's narrowing).
    pub fn to_i64_wrapping(&self) -> i64 {
        crate::value::bigint_low_i64(&self.to_bigint())
    }

    /// Java: `unscaledValue().bitLength()`.
    pub fn unscaled_bit_length(&self) -> u64 {
        crate::value::bit_length(&self.unscaled)
    }

    /// Exact `i64` if the value is integral and fits.
    pub fn to_i64_exact(&self) -> Option<i64> {
        if self.compare(&BigDecimal::from_bigint(self.to_bigint())) != Ordering::Equal {
            return None;
        }
        self.to_bigint().to_i64()
    }
}

impl fmt::Display for BigDecimal {
    /// Java: `BigDecimal#toString` (scientific notation when the adjusted exponent < -6).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let coeff = self.unscaled.abs().to_string();
        let sign = if self.unscaled.is_negative() { "-" } else { "" };
        let adjusted = -(self.scale as i64) + (coeff.len() as i64 - 1);
        if self.scale >= 0 && adjusted >= -6 {
            let scale = self.scale as usize;
            if scale == 0 {
                write!(f, "{sign}{coeff}")
            } else if coeff.len() > scale {
                let (a, b) = coeff.split_at(coeff.len() - scale);
                write!(f, "{sign}{a}.{b}")
            } else {
                write!(f, "{sign}0.{}{coeff}", "0".repeat(scale - coeff.len()))
            }
        } else {
            let (first, rest) = coeff.split_at(1);
            let mut out = format!("{sign}{first}");
            if !rest.is_empty() {
                out.push('.');
                out.push_str(rest);
            }
            out.push('E');
            if adjusted >= 0 {
                out.push('+');
            }
            out.push_str(&adjusted.to_string());
            f.write_str(&out)
        }
    }
}
