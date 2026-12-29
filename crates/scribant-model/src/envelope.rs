//! The object envelope: the fields the platform manages for every object (spec 4.2).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;

use crate::ids::{ObjectId, OrgId, PrincipalId};
use crate::names::TypeRef;

/// How deep the tree may go: an object has at most this many ancestors (spec 4.3, 6.4), so a
/// permission check or a path filter has a known maximum cost.
pub const MAX_ANCESTORS: usize = 32;

/// Where an object is in its lifecycle (spec 4.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// The normal state.
    Live,
    /// Removed by someone with `delete`, hidden from normal views, and restorable during the
    /// trash period.
    Trashed,
    /// Body and files destroyed; only a tombstone remains.
    Purged,
}

impl State {
    /// The name stored in the database.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Trashed => "trashed",
            Self::Purged => "purged",
        }
    }

    /// Reads a stored name.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "live" => Some(Self::Live),
            "trashed" => Some(Self::Trashed),
            "purged" => Some(Self::Purged),
            _ => None,
        }
    }
}

/// Who trashed an object, when, and which object's trashing took it there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trash {
    /// When it was trashed.
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    /// Who trashed it.
    pub by: PrincipalId,
    /// The object that was trashed: this one, or the ancestor whose subtree went to the trash
    /// together (spec 4.3). Restoring that object brings back exactly this set.
    pub root: ObjectId,
}

/// An object: the envelope fields of spec 4.2 and the body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Object {
    /// Permanent identity.
    pub id: ObjectId,
    /// The org it belongs to.
    pub org: OrgId,
    /// Its type and the version it was written with.
    #[serde(rename = "type")]
    pub type_ref: TypeRef,
    /// Its container; `None` only for the org root.
    pub parent: Option<ObjectId>,
    /// Its ancestors, from the org root down to its parent (spec 6.4).
    pub path: Vec<ObjectId>,
    /// Goes up by 1 on every committed change.
    pub version: u64,
    /// When it was created.
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    /// Who created it.
    pub created_by: PrincipalId,
    /// When it last changed.
    #[serde(with = "time::serde::rfc3339")]
    pub modified_at: OffsetDateTime,
    /// Who last changed it.
    pub modified_by: PrincipalId,
    /// The accountable person, who holds the Owner role.
    pub owner: PrincipalId,
    /// Whether grants flow down from the parent. Only containers may set it to false.
    pub inherits: bool,
    /// Whether what flows down is capped at Commenter, as in an announcement channel
    /// (decision 0052). Only an inheriting container is capped.
    pub inherits_capped: bool,
    /// Which retention policy applies, if set here.
    pub retention_class: Option<String>,
    /// A label such as Internal or Confidential.
    pub classification: Option<String>,
    /// Live, trashed or purged.
    pub state: State,
    /// Trash details while trashed.
    pub trash: Option<Trash>,
    /// The lifecycle state, for types that declare a lifecycle.
    pub lifecycle_state: Option<String>,
    /// Blocks purging.
    pub legal_hold: bool,
    /// The content, valid against the type's schema.
    pub body: Value,
}

impl Object {
    /// Is this the org root?
    #[must_use]
    pub fn is_root(&self) -> bool {
        self.parent.is_none()
    }

    /// How many ancestors it has. The org root has none.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.path.len()
    }
}
