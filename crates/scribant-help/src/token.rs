//! The form's token (decision 0194): the page is given one when it is opened, and posts it
//! with the question.
//!
//! A token says when it was given, and is signed, so that nobody makes their own. A post is
//! taken only with a token that is old enough for a person to have written something, not
//! so old that it was kept for later, and not used before. A program that posts without
//! opening the page, at once, or the same post many times, is turned away by it.
//!
//! The key is made when the service starts and is kept nowhere: a restart ends the tokens
//! given before it, and their pages are told to ask again.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::hmac;
use ring::rand::{SecureRandom as _, SystemRandom};

/// How long a token is taken for, in seconds: two hours, for a question written with care.
pub const MAX_AGE: u64 = 2 * 60 * 60;

/// A token's length in octets: when it was given, what makes it one of a kind, and its
/// signature.
const LENGTH: usize = 8 + NONCE + 32;
const NONCE: usize = 12;

/// The most used tokens remembered. Each is forgotten when its time is up, so this many
/// are held only if this many posts were taken in [`MAX_AGE`], which the limits prevent.
const MAX_USED: usize = 100_000;

/// Why a token is not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    /// It is not one of ours: not a token at all, or not signed by this service.
    #[error("the token is not one of ours")]
    Unknown,
    /// It was given less than the least time ago: no person writes that fast.
    #[error("the token was given too short a time ago")]
    TooSoon,
    /// It was given too long ago.
    #[error("the token is too old")]
    Expired,
    /// It was taken before.
    #[error("the token was used before")]
    Used,
}

impl Refused {
    /// The word the page is told, which it has a sentence for.
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            // A token from before a restart is unknown too: the page asks for another.
            Self::Unknown | Self::Expired | Self::Used => "expired",
            Self::TooSoon => "too_soon",
        }
    }
}

/// A token's parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    /// When it was given, in seconds since 1970.
    pub given: u64,
    /// What makes it one of a kind.
    pub nonce: [u8; NONCE],
    /// Its signature.
    pub signature: [u8; 32],
}

/// Reads a token's parts from its text, which anyone may have written. `None` if it is not
/// the form of one. It is fuzzed.
#[must_use]
pub fn read(token: &str) -> Option<Parts> {
    // A token is 70 characters; nothing longer is decoded.
    if token.len() > 2 * LENGTH {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(token).ok()?;
    let bytes: [u8; LENGTH] = bytes.try_into().ok()?;
    let (given, rest) = bytes.split_at(8);
    let (nonce, signature) = rest.split_at(NONCE);
    Some(Parts {
        given: u64::from_be_bytes(given.try_into().ok()?),
        nonce: nonce.try_into().ok()?,
        signature: signature.try_into().ok()?,
    })
}

/// The service could not get random octets from the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the system gave no random numbers")]
pub struct NoRandom;

/// Gives tokens, and takes each once.
pub struct Tokens {
    key: hmac::Key,
    random: SystemRandom,
    /// The least age a token is taken at, in seconds.
    least_age: u64,
    /// The tokens taken, by what makes each one of a kind, with when its time is up.
    used: Mutex<HashMap<[u8; NONCE], u64>>,
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tokens")
            .field("least_age", &self.least_age)
            .finish_non_exhaustive()
    }
}

impl Tokens {
    /// A giver of tokens with a new key, which takes none younger than `least_age` seconds.
    ///
    /// # Errors
    /// If the system gives no random numbers.
    pub fn new(least_age: u64) -> Result<Self, NoRandom> {
        let random = SystemRandom::new();
        let key = hmac::Key::generate(hmac::HMAC_SHA256, &random).map_err(|_| NoRandom)?;
        Ok(Self {
            key,
            random,
            least_age,
            used: Mutex::new(HashMap::new()),
        })
    }

    /// A token given at `now`, in seconds since 1970.
    ///
    /// # Errors
    /// If the system gives no random numbers.
    pub fn give(&self, now: u64) -> Result<String, NoRandom> {
        let mut bytes = [0u8; LENGTH];
        bytes[..8].copy_from_slice(&now.to_be_bytes());
        self.random
            .fill(&mut bytes[8..8 + NONCE])
            .map_err(|_| NoRandom)?;
        let signature = hmac::sign(&self.key, &bytes[..8 + NONCE]);
        bytes[8 + NONCE..].copy_from_slice(signature.as_ref());
        Ok(URL_SAFE_NO_PAD.encode(bytes))
    }

    /// Whether `token` would be taken at `now`, without taking it: asked before a post's
    /// body is read, so that nothing large is read for a token that is not ours.
    ///
    /// # Errors
    /// As [`Tokens::take`].
    pub fn check(&self, token: &str, now: u64) -> Result<(), Refused> {
        let parts = self.ours(token, now)?;
        let used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        if used.contains_key(&parts.nonce) {
            return Err(Refused::Used);
        }
        Ok(())
    }

    /// Takes `token` at `now`, once.
    ///
    /// # Errors
    /// If it is not ours, too young, too old, or taken before; see [`Refused`]. A token too
    /// young is not used up: its page may post it again in a moment.
    pub fn take(&self, token: &str, now: u64) -> Result<(), Refused> {
        let parts = self.ours(token, now)?;
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        if used.len() >= MAX_USED {
            used.retain(|_, until| *until >= now);
        }
        if used.len() >= MAX_USED {
            // More taken than the limits allow: none is forgotten early, so none is taken.
            return Err(Refused::Used);
        }
        if used
            .insert(parts.nonce, parts.given.saturating_add(MAX_AGE))
            .is_some()
        {
            return Err(Refused::Used);
        }
        Ok(())
    }

    /// The parts of `token`, if this service gave it and it is of an age to be taken.
    fn ours(&self, token: &str, now: u64) -> Result<Parts, Refused> {
        let parts = read(token).ok_or(Refused::Unknown)?;
        let mut signed = [0u8; 8 + NONCE];
        signed[..8].copy_from_slice(&parts.given.to_be_bytes());
        signed[8..].copy_from_slice(&parts.nonce);
        hmac::verify(&self.key, &signed, &parts.signature).map_err(|_| Refused::Unknown)?;
        // A token from a clock ahead of ours is as young as can be.
        let age = now.saturating_sub(parts.given);
        if age < self.least_age {
            return Err(Refused::TooSoon);
        }
        if age > MAX_AGE {
            return Err(Refused::Expired);
        }
        Ok(parts)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn a_token_is_taken_once_when_a_person_could_have_written() {
        let tokens = Tokens::new(4).unwrap();
        let token = tokens.give(NOW).unwrap();
        assert_ne!(token, tokens.give(NOW).unwrap());
        // Too soon, and not used up by it.
        assert_eq!(tokens.take(&token, NOW + 3), Err(Refused::TooSoon));
        assert_eq!(tokens.check(&token, NOW + 3), Err(Refused::TooSoon));
        // Asking whether it would be taken does not take it.
        assert_eq!(tokens.check(&token, NOW + 4), Ok(()));
        assert_eq!(tokens.take(&token, NOW + 4), Ok(()));
        assert_eq!(tokens.take(&token, NOW + 5), Err(Refused::Used));
        assert_eq!(tokens.check(&token, NOW + 5), Err(Refused::Used));
        // Kept too long.
        let old = tokens.give(NOW).unwrap();
        assert_eq!(tokens.take(&old, NOW + MAX_AGE + 1), Err(Refused::Expired));
        assert_eq!(tokens.take(&old, NOW + MAX_AGE), Ok(()));
        // Given by a clock ahead of ours: young, never old.
        let ahead = tokens.give(NOW + 60).unwrap();
        assert_eq!(tokens.take(&ahead, NOW), Err(Refused::TooSoon));
    }

    #[test]
    fn nobody_makes_their_own() {
        let tokens = Tokens::new(0).unwrap();
        let token = tokens.give(NOW).unwrap();
        // Another service's, or one from before a restart.
        assert_eq!(
            Tokens::new(0).unwrap().take(&token, NOW),
            Err(Refused::Unknown)
        );
        // Its time changed, to make it older.
        let mut bytes = URL_SAFE_NO_PAD.decode(&token).unwrap();
        bytes[7] ^= 1;
        assert_eq!(
            tokens.take(&URL_SAFE_NO_PAD.encode(&bytes), NOW),
            Err(Refused::Unknown)
        );
        for not_one in ["", "abc", "====", &"A".repeat(200), "né"] {
            assert_eq!(
                tokens.take(not_one, NOW),
                Err(Refused::Unknown),
                "{not_one}"
            );
        }
        assert_eq!(tokens.take(&token, NOW), Ok(()));
        assert_eq!(Refused::Unknown.code(), "expired");
        assert_eq!(Refused::TooSoon.code(), "too_soon");
    }

    #[test]
    fn a_token_reads_back_as_it_was_given() {
        let tokens = Tokens::new(0).unwrap();
        let parts = read(&tokens.give(NOW).unwrap()).unwrap();
        assert_eq!(parts.given, NOW);
    }
}
