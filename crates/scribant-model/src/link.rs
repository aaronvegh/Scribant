//! Links: typed, directed edges between two objects of one org (spec 4.5, decision 0029).
//!
//! A link carries a relationship, never access. Creating one needs `edit` on the source and
//! `view` on the target. A reader sees a link only if they can view the far end; otherwise an
//! attachment or a reply shows as a restricted item, so that what is shown is not misleading,
//! and the other types are left out.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::ids::{ObjectId, PrincipalId};

/// What a link means. Plugins define their own types in Phase 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkType {
    /// The source mentions or cites the target.
    References,
    /// The target is a file attached to the source.
    Attachment,
    /// The source replies to the target.
    ReplyTo,
    /// The two are related.
    RelatesTo,
    /// The source duplicates the target.
    DuplicateOf,
}

impl LinkType {
    /// Every link type.
    pub const ALL: [Self; 5] = [
        Self::References,
        Self::Attachment,
        Self::ReplyTo,
        Self::RelatesTo,
        Self::DuplicateOf,
    ];

    /// Its name, as stored and as plugins write it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::References => "references",
            Self::Attachment => "attachment",
            Self::ReplyTo => "reply_to",
            Self::RelatesTo => "relates_to",
            Self::DuplicateOf => "duplicate_of",
        }
    }

    /// Whether a link to a target the reader cannot view is shown as a restricted item, rather
    /// than left out (spec 4.5).
    #[must_use]
    pub const fn shows_restricted(self) -> bool {
        matches!(self, Self::Attachment | Self::ReplyTo)
    }
}

impl fmt::Display for LinkType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Not a link type.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a link type")]
pub struct UnknownLinkType(pub String);

impl FromStr for LinkType {
    type Err = UnknownLinkType;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|t| t.as_str() == s)
            .ok_or_else(|| UnknownLinkType(s.to_owned()))
    }
}

/// A link, as a reader sees it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// Where it starts.
    pub source: ObjectId,
    /// Where it goes; `None` when the reader cannot view it and the type shows it as
    /// restricted.
    pub target: Option<ObjectId>,
    /// What it means.
    pub link_type: LinkType,
    /// Who made it.
    pub created_by: PrincipalId,
    /// When.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_types_round_trip_by_name() {
        for t in LinkType::ALL {
            assert_eq!(t.as_str().parse::<LinkType>(), Ok(t));
            assert_eq!(
                serde_json::to_value(t).ok(),
                Some(serde_json::Value::String(t.as_str().into()))
            );
        }
        assert!("blocks".parse::<LinkType>().is_err());
    }
}
