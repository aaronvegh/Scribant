//! Counts in Yjs bytes, checked before `yrs` reads them (decision 0117).
//!
//! A Yjs update, state vector or snapshot says how many entries follow, and `yrs` reserves
//! room for that many before it reads them. The count comes from the network: five bytes can
//! claim four thousand million entries. `yrs` reserves fallibly, so a claim the machine cannot
//! meet is a decoding error. One it can meet is granted, and a hash table that large has its
//! control bytes written at once, which is real memory, held until the next read fails.
//!
//! Every entry takes at least a byte, so a count greater than the bytes that follow it is
//! never genuine. The checks here read the counts that are found without decoding blocks, as
//! `yrs` reads them, and refuse such a claim before `yrs` sees it:
//!
//! - a state vector's entries;
//! - a snapshot's, after its delete set;
//! - an update's clients, and its first client's blocks.
//!
//! Bytes that end, or go wrong, before a count is reached are left for `yrs` to refuse, since
//! it stops at the same place.

use crate::{DocError, Result};

/// The fewest bytes one entry of a state vector takes: a client and a clock.
const STATE_ENTRY_BYTES: usize = 2;

/// The fewest bytes one client's part of an update takes: its count of blocks, the client and
/// a clock.
const CLIENT_BYTES: usize = 3;

/// The most bytes of one variable-length integer, as `yrs` reads them.
const MAX_VAR_BYTES: usize = 11;

/// Reads the integers of Yjs's v1 encoding, as `yrs` does.
struct Reader<'a> {
    bytes: &'a [u8],
    next: usize,
}

impl<'a> Reader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, next: 0 }
    }

    fn left(&self) -> usize {
        self.bytes.len() - self.next
    }

    /// An unsigned integer read as 32 bits: seven bits a byte, lowest first. Like `yrs`, and
    /// Yjs before it, this takes up to eleven bytes and lets the bits past the 32nd wrap round,
    /// so the count is the one `yrs` will read. `None` where `yrs` fails.
    fn var_u32(&mut self) -> Option<u32> {
        let mut number = 0_u32;
        let mut shift = 0_u32;
        for _ in 0..MAX_VAR_BYTES {
            let byte = *self.bytes.get(self.next)?;
            self.next += 1;
            number |= u32::from(byte & 0x7f).wrapping_shl(shift);
            shift += 7;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    /// Passes an integer of any width. `None` where `yrs` fails.
    fn skip_var(&mut self) -> Option<()> {
        self.var_u32().map(|_| ())
    }

    /// A count of entries of at least `each` bytes. An error if more are claimed than the
    /// bytes left could hold.
    fn count(&mut self, each: usize, what: &str) -> Result<Option<usize>> {
        let Some(count) = self.var_u32() else {
            return Ok(None);
        };
        // A `u32` fits a `usize` on every platform Scribant builds for.
        let count = usize::try_from(count).unwrap_or(usize::MAX);
        let room = self.left() / each;
        if count > room {
            return Err(DocError::Malformed(format!(
                "{count} {what} claimed where {room} fit"
            )));
        }
        Ok(Some(count))
    }
}

/// Checks a state vector's count of entries.
///
/// # Errors
/// [`DocError::Malformed`] if it claims more than its bytes could hold.
pub(crate) fn check_state_vector(bytes: &[u8]) -> Result<()> {
    state_vector(&mut Reader::new(bytes))
}

fn state_vector(reader: &mut Reader<'_>) -> Result<()> {
    reader
        .count(STATE_ENTRY_BYTES, "state vector entries")
        .map(|_| ())
}

/// Checks a snapshot: its delete set is passed, and its state vector's count checked.
///
/// # Errors
/// [`DocError::Malformed`] if the state vector claims more than its bytes could hold.
pub(crate) fn check_snapshot(bytes: &[u8]) -> Result<()> {
    let mut reader = Reader::new(bytes);
    if delete_set(&mut reader).is_none() {
        return Ok(());
    }
    state_vector(&mut reader)
}

/// Passes a delete set: a count of clients, and for each its id and a count of ranges, each a
/// clock and a length. `yrs` reserves nothing for these counts, and each loop here ends with
/// the bytes. `None` where the bytes end first.
fn delete_set(reader: &mut Reader<'_>) -> Option<()> {
    let clients = reader.var_u32()?;
    for _ in 0..clients {
        reader.skip_var()?;
        let ranges = reader.var_u32()?;
        for _ in 0..ranges {
            reader.skip_var()?;
            reader.skip_var()?;
        }
    }
    Some(())
}

/// Checks an update's count of clients, and the first client's count of blocks. The counts
/// after that lie past blocks, which only `yrs` reads.
///
/// # Errors
/// [`DocError::Malformed`] if either claims more than the bytes could hold.
pub(crate) fn check_update(bytes: &[u8]) -> Result<()> {
    let mut reader = Reader::new(bytes);
    match reader.count(CLIENT_BYTES, "clients")? {
        None | Some(0) => Ok(()),
        Some(_) => reader.count(1, "blocks").map(|_| ()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A count of 2³¹ in five bytes.
    const HUGE: [u8; 5] = [0x80, 0x80, 0x80, 0x80, 0x08];

    #[test]
    fn a_count_past_the_bytes_is_refused() {
        assert!(matches!(
            check_state_vector(&HUGE),
            Err(DocError::Malformed(_))
        ));
        assert!(matches!(check_update(&HUGE), Err(DocError::Malformed(_))));
        // One client, whose blocks are claimed by the thousand million.
        let mut update = vec![1];
        update.extend(HUGE);
        update.extend([7, 0]);
        assert!(matches!(check_update(&update), Err(DocError::Malformed(_))));
        // An empty delete set, then the state vector.
        let mut snapshot = vec![0];
        snapshot.extend(HUGE);
        assert!(matches!(
            check_snapshot(&snapshot),
            Err(DocError::Malformed(_))
        ));
        // A delete set of one client with one range, then the state vector.
        let mut snapshot = vec![1, 7, 1, 0, 3];
        snapshot.extend(HUGE);
        assert!(matches!(
            check_snapshot(&snapshot),
            Err(DocError::Malformed(_))
        ));
    }

    #[test]
    fn the_weekly_fuzz_runs_input_is_refused() {
        // What the fuzzer found on 2026-11-23: an empty delete set, then a state vector whose
        // count, in eight bytes with the high bits wrapped round as `yrs` reads it, is in the
        // thousands of millions.
        let found = [
            0x00, 0xff, 0xba, 0x89, 0xcf, 0x96, 0x9e, 0xc1, 0x08, 0x11, 0x00,
        ];
        assert!(matches!(
            check_snapshot(&found),
            Err(DocError::Malformed(_))
        ));
    }

    #[test]
    fn counts_that_fit_pass() {
        // Two entries, of a client and a clock each.
        assert_eq!(check_state_vector(&[2, 7, 1, 9, 4]), Ok(()));
        // Nothing, and bytes that end inside a count, are for `yrs` to refuse.
        assert_eq!(check_state_vector(&[]), Ok(()));
        assert_eq!(check_state_vector(&[0x80]), Ok(()));
        assert_eq!(check_snapshot(&[5, 1]), Ok(()));
        assert_eq!(check_update(&[0, 0]), Ok(()));
    }
}
