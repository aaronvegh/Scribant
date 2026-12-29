//! Exact decimals for `decimal` fields (spec 4.4).
//!
//! JSON numbers are binary floating point, so a decimal field travels as a string such as
//! `"-12.50"` and is compared exactly, digit by digit. No arithmetic is needed: the model only
//! checks values against a field's bounds.

use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The most digits a decimal may have, before and after the point together.
pub const MAX_DIGITS: usize = 38;

/// An exact decimal number, kept in a canonical form: no leading zeros in the integer part,
/// no trailing zeros in the fraction, and no negative zero.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Decimal {
    negative: bool,
    integer: String,
    fraction: String,
}

/// Why a string is not a decimal.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}` is not a decimal: write digits with an optional `-` and `.`, at most {MAX_DIGITS} digits, for example `-12.50`"
)]
pub struct DecimalError(String);

impl FromStr for Decimal {
    type Err = DecimalError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let err = || DecimalError(s.to_owned());
        let (negative, unsigned) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s),
        };
        let (integer, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
        let all_digits = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
        if integer.is_empty()
            || !all_digits(integer)
            || !all_digits(fraction)
            || (unsigned.contains('.') && fraction.is_empty())
            || integer.len() + fraction.len() > MAX_DIGITS
        {
            return Err(err());
        }
        let integer = integer.trim_start_matches('0');
        let fraction = fraction.trim_end_matches('0');
        let integer = if integer.is_empty() { "0" } else { integer };
        let is_zero = integer == "0" && fraction.is_empty();
        Ok(Self {
            negative: negative && !is_zero,
            integer: integer.to_owned(),
            fraction: fraction.to_owned(),
        })
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.negative {
            f.write_str("-")?;
        }
        f.write_str(&self.integer)?;
        if !self.fraction.is_empty() {
            write!(f, ".{}", self.fraction)?;
        }
        Ok(())
    }
}

impl Decimal {
    fn cmp_magnitude(&self, other: &Self) -> Ordering {
        self.integer
            .len()
            .cmp(&other.integer.len())
            .then_with(|| self.integer.cmp(&other.integer))
            .then_with(|| self.fraction.cmp(&other.fraction))
    }
}

impl Ord for Decimal {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.negative, other.negative) {
            (false, true) => Ordering::Greater,
            (true, false) => Ordering::Less,
            (false, false) => self.cmp_magnitude(other),
            (true, true) => other.cmp_magnitude(self),
        }
    }
}

impl PartialOrd for Decimal {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Serialize for Decimal {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Decimal {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        s.parse().map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn d(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    #[test]
    fn parses_and_canonicalises() {
        assert_eq!(d("012.500").to_string(), "12.5");
        assert_eq!(d("-0.0").to_string(), "0");
        assert_eq!(d("-0.010").to_string(), "-0.01");
        assert_eq!(d("7").to_string(), "7");
        for bad in [
            "",
            "-",
            ".5",
            "5.",
            "1e3",
            "+1",
            "1.2.3",
            " 1",
            "1,5",
            &"9".repeat(39),
        ] {
            assert!(bad.parse::<Decimal>().is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn orders_exactly() {
        assert!(d("10") > d("9.99"));
        assert!(d("-10") < d("-9.99"));
        assert!(d("0.1") > d("0.09"));
        assert!(d("-0.1") < d("0"));
        assert_eq!(d("1.10").cmp(&d("1.1")), Ordering::Equal);
        // Beyond f64 precision.
        assert!(d("12345678901234567890.000000000000000001") > d("12345678901234567890"));
    }

    proptest! {
        /// Agrees with exact integer arithmetic on scaled values.
        #[test]
        fn matches_scaled_integers(a in -1_000_000_000i64..1_000_000_000, b in -1_000_000_000i64..1_000_000_000, scale in 0u32..6) {
            let show = |v: i64| {
                let p = 10i64.pow(scale);
                let sign = if v < 0 { "-" } else { "" };
                let (i, f) = (v.abs() / p, v.abs() % p);
                if scale == 0 { format!("{sign}{i}") } else { format!("{sign}{i}.{f:0width$}", width = scale as usize) }
            };
            prop_assert_eq!(d(&show(a)).cmp(&d(&show(b))), a.cmp(&b));
            prop_assert_eq!(d(&d(&show(a)).to_string()), d(&show(a)));
        }
    }
}
