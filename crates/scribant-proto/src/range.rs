//! HTTP `Range` requests (RFC 9110, section 14), for downloads that stream and resume (spec
//! 5.9): the server's, and the client's own `scribant-blob://` views of cached files. One range
//! is served; a request for several is answered whole, as the RFC allows.

use std::ops::Range;

/// What a `Range` header asks of a resource of a known size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requested {
    /// The whole resource: no header, one this service does not serve, or several ranges.
    Whole,
    /// These bytes.
    Part(Range<u64>),
    /// Nothing the resource holds: answered 416.
    Unsatisfiable,
}

/// The most characters of a header this parser reads.
const MAX_HEADER: usize = 256;

fn number(text: &str) -> Option<u64> {
    if text.is_empty() || text.len() > 20 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// Reads a `Range` header for a resource of `size` bytes.
#[must_use]
pub fn requested(header: Option<&str>, size: u64) -> Requested {
    let Some(header) = header else {
        return Requested::Whole;
    };
    if header.len() > MAX_HEADER {
        return Requested::Whole;
    }
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return Requested::Whole;
    };
    if spec.contains(',') {
        return Requested::Whole;
    }
    let Some((first, last)) = spec.trim().split_once('-') else {
        return Requested::Whole;
    };
    let (first, last) = (first.trim(), last.trim());
    match (first.is_empty(), last.is_empty()) {
        // `bytes=-n`: the last n bytes.
        (true, false) => match number(last) {
            Some(0) => Requested::Unsatisfiable,
            Some(_) if size == 0 => Requested::Unsatisfiable,
            Some(n) => Requested::Part(size.saturating_sub(n)..size),
            None => Requested::Whole,
        },
        // `bytes=a-`: from a to the end.
        (false, true) => match number(first) {
            Some(a) if a < size => Requested::Part(a..size),
            Some(_) => Requested::Unsatisfiable,
            None => Requested::Whole,
        },
        // `bytes=a-b`, inclusive, cut to the end.
        (false, false) => match (number(first), number(last)) {
            (Some(a), Some(b)) if a <= b => {
                if a >= size {
                    Requested::Unsatisfiable
                } else {
                    Requested::Part(a..b.saturating_add(1).min(size))
                }
            }
            _ => Requested::Whole,
        },
        (true, true) => Requested::Whole,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn ranges_read_as_the_rfc_says() {
        let r = |h: &str| requested(Some(h), 1000);
        assert_eq!(requested(None, 1000), Requested::Whole);
        assert_eq!(r("bytes=0-499"), Requested::Part(0..500));
        assert_eq!(r("bytes=500-"), Requested::Part(500..1000));
        assert_eq!(r("bytes=-200"), Requested::Part(800..1000));
        assert_eq!(r("bytes=-5000"), Requested::Part(0..1000));
        assert_eq!(r("bytes=900-5000"), Requested::Part(900..1000));
        assert_eq!(r("bytes=1000-"), Requested::Unsatisfiable);
        assert_eq!(r("bytes=1000-1001"), Requested::Unsatisfiable);
        assert_eq!(r("bytes=-0"), Requested::Unsatisfiable);
        assert_eq!(r("bytes=5-1"), Requested::Whole);
        assert_eq!(r("bytes=0-1,5-6"), Requested::Whole);
        assert_eq!(r("items=0-1"), Requested::Whole);
        assert_eq!(r("bytes=a-b"), Requested::Whole);
        assert_eq!(r("bytes=+1-2"), Requested::Whole);
        assert_eq!(r("bytes=-"), Requested::Whole);
        assert_eq!(r("bytes=99999999999999999999999-"), Requested::Whole);
        assert_eq!(requested(Some("bytes=-1"), 0), Requested::Unsatisfiable);
        assert_eq!(requested(Some("bytes=0-"), 0), Requested::Unsatisfiable);
    }

    proptest! {
        #[test]
        fn a_range_served_lies_within_the_resource(header in ".{0,40}", size in 0u64..10_000) {
            if let Requested::Part(range) = requested(Some(&header), size) {
                prop_assert!(range.start < range.end);
                prop_assert!(range.end <= size);
            }
        }
    }
}
