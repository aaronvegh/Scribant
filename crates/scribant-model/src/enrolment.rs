//! Enrolment codes (spec 5.3, 10.3, decision 0011).
//!
//! A code is 20 symbols of Crockford's base 32, which carry 100 random bits, shown in four
//! groups of five: `7K3QD-M0XWE-4RT9B-HZ2NV`. People read codes aloud and type them from
//! paper, so reading forgives what is easily confused: case, hyphens and spaces are ignored,
//! `O` reads as `0`, and `I` and `L` read as `1`.
//!
//! The server stores only a hash of each code ([`EnrolmentCode::hash`]). With 100 random bits,
//! a plain hash cannot be reversed by guessing.

use std::fmt;

use sha2::{Digest, Sha256};

/// The symbols of Crockford's base 32.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Symbols in a code.
const SYMBOLS: usize = 20;

/// Symbols in each group when shown.
const GROUP: usize = 5;

/// The domain separator for code hashes.
const HASH_CONTEXT: &[u8] = b"coldline-enrolment-code-v1\0";

/// A single-use enrolment code.
#[derive(Clone, PartialEq, Eq)]
pub struct EnrolmentCode([u8; SYMBOLS]);

/// Text that is not an enrolment code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not an enrolment code")]
pub struct InvalidCode;

impl EnrolmentCode {
    /// The random bytes a code is made from. Only the first 100 bits are used.
    pub const RANDOM_BYTES: usize = 13;

    /// Makes a code from random bytes, which the caller takes from the system's generator.
    #[must_use]
    pub fn from_random(random: &[u8; Self::RANDOM_BYTES]) -> Self {
        let mut symbols = [0u8; SYMBOLS];
        for (i, symbol) in symbols.iter_mut().enumerate() {
            // Five bits at a time, from the most significant bit of the first byte.
            let bit = i * 5;
            let pair = u16::from(random[bit / 8]) << 8
                | u16::from(random.get(bit / 8 + 1).copied().unwrap_or(0));
            let index = (pair >> (11 - bit % 8)) & 0x1f;
            *symbol = ALPHABET[usize::from(index)];
        }
        Self(symbols)
    }

    /// Reads a code as a person typed it.
    ///
    /// # Errors
    /// If `text` is not 20 symbols of the alphabet, ignoring case, hyphens and spaces.
    pub fn parse(text: &str) -> Result<Self, InvalidCode> {
        let mut symbols = [0u8; SYMBOLS];
        let mut count = 0;
        for c in text.chars() {
            if c == '-' || c.is_whitespace() {
                continue;
            }
            let c = match c.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            let byte = u8::try_from(c).map_err(|_| InvalidCode)?;
            if !ALPHABET.contains(&byte) {
                return Err(InvalidCode);
            }
            *symbols.get_mut(count).ok_or(InvalidCode)? = byte;
            count += 1;
        }
        if count == SYMBOLS {
            Ok(Self(symbols))
        } else {
            Err(InvalidCode)
        }
    }

    /// The hash the server stores and looks the code up by.
    #[must_use]
    pub fn hash(&self) -> [u8; 32] {
        let mut hasher = Sha256::new();
        hasher.update(HASH_CONTEXT);
        hasher.update(self.0);
        hasher.finalize().into()
    }
}

impl fmt::Display for EnrolmentCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, group) in self.0.chunks(GROUP).enumerate() {
            if i > 0 {
                f.write_str("-")?;
            }
            for &symbol in group {
                write!(f, "{}", char::from(symbol))?;
            }
        }
        Ok(())
    }
}

impl fmt::Debug for EnrolmentCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A code is a secret until it is used.
        f.write_str("EnrolmentCode(…)")
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn shows_in_groups_and_reads_back() {
        let code = EnrolmentCode::from_random(&[0xa5; 13]);
        let shown = code.to_string();
        assert_eq!(shown.len(), 23);
        assert_eq!(shown.matches('-').count(), 3);
        assert_eq!(EnrolmentCode::parse(&shown).unwrap(), code);
    }

    #[test]
    fn reading_forgives_what_is_easily_confused() {
        let code = EnrolmentCode::parse("01234-56789-ABCDE-FGHJK").unwrap();
        for typed in [
            "o1234 56789 abcde fghjk",
            "OI234-56789-ABCDE-FGHJK",
            "0L23456789abcdefghjk",
        ] {
            assert_eq!(EnrolmentCode::parse(typed).unwrap(), code, "{typed}");
        }
    }

    #[test]
    fn refuses_what_is_not_a_code() {
        for typed in [
            "",
            "01234-56789-ABCDE-FGHJ",
            "01234-56789-ABCDE-FGHJKM",
            "01234-56789-ABCDE-FGHJU",
            "01234-56789-ABCDE-FGHJ!",
            "01234-56789-ABCDE-FGHJÉ",
        ] {
            assert!(EnrolmentCode::parse(typed).is_err(), "{typed}");
        }
    }

    #[test]
    fn the_hash_depends_on_the_code() {
        let a = EnrolmentCode::from_random(&[1; 13]);
        let b = EnrolmentCode::from_random(&[2; 13]);
        assert_ne!(a.hash(), b.hash());
        assert_eq!(
            a.hash(),
            EnrolmentCode::parse(&a.to_string()).unwrap().hash()
        );
    }

    #[test]
    fn debug_hides_the_code() {
        let code = EnrolmentCode::from_random(&[3; 13]);
        assert!(!format!("{code:?}").contains(&code.to_string()[..5]));
    }

    proptest! {
        #[test]
        fn every_code_reads_back(random: [u8; 13]) {
            let code = EnrolmentCode::from_random(&random);
            prop_assert_eq!(EnrolmentCode::parse(&code.to_string()).unwrap(), code.clone());
            prop_assert_eq!(EnrolmentCode::parse(&code.to_string().to_lowercase()).unwrap(), code);
        }

        #[test]
        fn codes_carry_100_bits(random: [u8; 13], bit in 0usize..100) {
            let mut flipped = random;
            flipped[bit / 8] ^= 0x80 >> (bit % 8);
            prop_assert_ne!(
                EnrolmentCode::from_random(&random),
                EnrolmentCode::from_random(&flipped)
            );
        }

        #[test]
        fn reading_never_panics(text in "\\PC{0,40}") {
            let _ = EnrolmentCode::parse(&text);
        }
    }
}
