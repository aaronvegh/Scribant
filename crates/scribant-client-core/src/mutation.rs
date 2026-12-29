//! Mutations as the client keeps them in its outbox (spec 5.7).
//!
//! A [`Mutation`] is one change, with an id the client chose. It is written to the local
//! database before anything else, shown at once as pending, and sent when the client is
//! connected. Its [`Outcome`] is what the server answered.

use scribant_model::{AnnotationId, ObjectId, PrincipalId};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One change, as the outbox keeps it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mutation {
    /// A `UUIDv7` the client chose. The server returns exactly one result for it, however many
    /// times it is sent.
    pub id: Uuid,
    /// What it does.
    pub op: Op,
}

/// What a mutation does. Each operation but `Create`, `Grant`, `Revoke` and the annotation
/// changes names the version of its object it was based on (spec 5.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Op {
    /// Creates an object, with an id the client chose.
    Create {
        /// The new object's id, a `UUIDv7`.
        object: ObjectId,
        /// Its type, such as `coldline.space`.
        type_name: String,
        /// Where it goes.
        parent: ObjectId,
        /// Its body, valid against its type.
        body: serde_json::Value,
        /// Its owner, if not the creator.
        owner: Option<PrincipalId>,
        /// Whether grants flow down from the parent.
        inherits: bool,
        /// A classification label, if any.
        classification: Option<String>,
        /// A retention class, if any.
        retention_class: Option<String>,
    },
    /// Changes the body fields it names; a null value removes a field.
    Update {
        /// The object.
        object: ObjectId,
        /// The version it was based on.
        base: u64,
        /// The fields to change.
        patch: serde_json::Map<String, serde_json::Value>,
    },
    /// Moves an object to another container.
    Move {
        /// The object.
        object: ObjectId,
        /// The version it was based on.
        base: u64,
        /// Its new container.
        parent: ObjectId,
    },
    /// Moves an object, and everything below it, to the trash.
    Trash {
        /// The object.
        object: ObjectId,
        /// The version it was based on.
        base: u64,
    },
    /// Brings an object back from the trash.
    Restore {
        /// The object.
        object: ObjectId,
        /// The version it was based on.
        base: u64,
    },
    /// Moves an object to another lifecycle state.
    Transition {
        /// The object.
        object: ObjectId,
        /// The version it was based on.
        base: u64,
        /// The state to move to.
        to: String,
    },
    /// Grants a role on an object.
    Grant {
        /// The object.
        object: ObjectId,
        /// Who gets the role.
        principal: PrincipalId,
        /// The role.
        role: String,
        /// When the grant lapses, in microseconds since the epoch, if it does.
        expires_at: Option<i64>,
        /// Why, for the audit log.
        reason: String,
    },
    /// Removes a grant.
    Revoke {
        /// The object the grant is on, for ordering the outbox.
        object: ObjectId,
        /// The grant's id.
        grant: Uuid,
    },
    /// Switches inheritance on a container.
    SetInherits {
        /// The object.
        object: ObjectId,
        /// The version it was based on.
        base: u64,
        /// Whether grants flow down from the parent.
        inherits: bool,
        /// Whether what flows down is capped at Commenter (decision 0052). Absent in outboxes
        /// written before it existed.
        #[serde(default)]
        capped: bool,
        /// Whether to copy the inherited grants when switching it off.
        copy_inherited: bool,
    },
    /// Hands ownership to someone else.
    TransferOwner {
        /// The object.
        object: ObjectId,
        /// The version it was based on.
        base: u64,
        /// The new owner.
        owner: PrincipalId,
    },
    /// Sets the user's annotation of `kind`, or the object's for a kind with one per object
    /// (decision 0028). It has no base version: the last one set wins.
    Annotate {
        /// The annotated object.
        object: ObjectId,
        /// The kind, such as `coldline.reaction`. Stored as `annotationKind`: `kind` is the
        /// operation's tag.
        #[serde(rename = "annotationKind")]
        kind: String,
        /// Tells apart several of one kind; empty for a kind without keys.
        key: String,
        /// The value, valid against the kind.
        value: serde_json::Value,
    },
    /// Removes an annotation.
    ClearAnnotation {
        /// The annotated object.
        object: ObjectId,
        /// The kind.
        #[serde(rename = "annotationKind")]
        kind: String,
        /// Its key; empty for a kind without keys.
        key: String,
        /// Whose it is: `None` for the user's own, or the object's for a kind with one per
        /// object.
        holder: Option<PrincipalId>,
    },
    /// Asks an app to do something (decisions 0053, 0054). The mutation's id is the action's,
    /// so the app runs it at most once however many times it is sent. It has no base version:
    /// an input that needs one carries it.
    Act {
        /// The object it is about, which orders it with other changes to that object: for a
        /// new message, the message's id, which the client chose; otherwise the message or
        /// channel it changes.
        object: ObjectId,
        /// The app, such as `coldline.chat`.
        app: String,
        /// The action, such as `message.post`.
        name: String,
        /// The object the action is aimed at, if the app takes one.
        target: Option<ObjectId>,
        /// The action's input.
        input: serde_json::Value,
    },
}

impl Op {
    /// The place it makes, if it makes one: a space, a folder or an issue list.
    #[must_use]
    pub fn place_made(&self) -> Option<ObjectId> {
        match self {
            Self::Create {
                object, type_name, ..
            } if type_name == scribant_model::builtin::space().as_str()
                || type_name == scribant_model::builtin::folder().as_str() =>
            {
                Some(*object)
            }
            Self::Act {
                object, app, name, ..
            } if app == crate::issues::APP && name == "list.create" => Some(*object),
            _ => None,
        }
    }

    /// The object it changes. Mutations of one object are sent in order (spec 5.7).
    #[must_use]
    pub const fn object(&self) -> ObjectId {
        match self {
            Self::Create { object, .. }
            | Self::Update { object, .. }
            | Self::Move { object, .. }
            | Self::Trash { object, .. }
            | Self::Restore { object, .. }
            | Self::Transition { object, .. }
            | Self::Grant { object, .. }
            | Self::Revoke { object, .. }
            | Self::SetInherits { object, .. }
            | Self::TransferOwner { object, .. }
            | Self::Annotate { object, .. }
            | Self::ClearAnnotation { object, .. }
            | Self::Act { object, .. } => *object,
        }
    }

    /// Whether it changes an annotation rather than the object itself. Such a change leaves
    /// the object's version alone, so it never takes part in rebasing (decision 0028).
    #[must_use]
    pub const fn is_annotation(&self) -> bool {
        matches!(self, Self::Annotate { .. } | Self::ClearAnnotation { .. })
    }

    /// What it carries that may name other objects: a body, a patch, an annotation's value or
    /// an action's input. Files it names must exist before it is sent (decision 0076).
    #[must_use]
    pub fn content(&self) -> Option<serde_json::Value> {
        match self {
            Self::Create { body, .. } => Some(body.clone()),
            Self::Update { patch, .. } => Some(serde_json::Value::Object(patch.clone())),
            Self::Annotate { value, .. } => Some(value.clone()),
            Self::Act { input, .. } => Some(input.clone()),
            _ => None,
        }
    }

    /// The places it posts in, which later posts there follow in order: for an action, the
    /// conversation or thread it names, and the object it makes, which replies to it name
    /// (decision 0076).
    #[must_use]
    pub fn places(&self) -> Vec<String> {
        let Self::Act { input, object, .. } = self else {
            return Vec::new();
        };
        let mut places = vec![object.to_string()];
        for field in ["conversation", "on"] {
            if let Some(place) = input.get(field).and_then(serde_json::Value::as_str) {
                places.push(place.to_owned());
            }
        }
        places
    }

    /// Whether it asks an app to act, rather than changing an object itself.
    #[must_use]
    pub const fn is_action(&self) -> bool {
        matches!(self, Self::Act { .. })
    }

    /// The version it was based on, for the operations that have one.
    #[must_use]
    pub const fn base(&self) -> Option<u64> {
        match self {
            Self::Update { base, .. }
            | Self::Move { base, .. }
            | Self::Trash { base, .. }
            | Self::Restore { base, .. }
            | Self::Transition { base, .. }
            | Self::SetInherits { base, .. }
            | Self::TransferOwner { base, .. } => Some(*base),
            Self::Create { .. }
            | Self::Grant { .. }
            | Self::Revoke { .. }
            | Self::Annotate { .. }
            | Self::ClearAnnotation { .. }
            | Self::Act { .. } => None,
        }
    }

    /// The same operation based on `version` instead.
    #[must_use]
    pub fn rebased(mut self, version: u64) -> Self {
        match &mut self {
            Self::Update { base, .. }
            | Self::Move { base, .. }
            | Self::Trash { base, .. }
            | Self::Restore { base, .. }
            | Self::Transition { base, .. }
            | Self::SetInherits { base, .. }
            | Self::TransferOwner { base, .. } => *base = version,
            Self::Create { .. }
            | Self::Grant { .. }
            | Self::Revoke { .. }
            | Self::Annotate { .. }
            | Self::ClearAnnotation { .. }
            | Self::Act { .. } => {}
        }
        self
    }

    /// Its name, as the UI and the logs show it.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Create { .. } => "create",
            Self::Update { .. } => "update",
            Self::Move { .. } => "move",
            Self::Trash { .. } => "trash",
            Self::Restore { .. } => "restore",
            Self::Transition { .. } => "transition",
            Self::Grant { .. } => "grant",
            Self::Revoke { .. } => "revoke",
            Self::SetInherits { .. } => "setInherits",
            Self::TransferOwner { .. } => "transferOwner",
            Self::Annotate { .. } => "annotate",
            Self::ClearAnnotation { .. } => "clearAnnotation",
            Self::Act { .. } => "act",
        }
    }
}

/// What the server answered for a mutation (spec 5.7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Outcome {
    /// Applied, at `seq`, making `version`. It is final once the cursor reaches `seq`.
    Committed {
        /// The object's new version.
        version: u64,
        /// The sequence number it was committed at; 0 if it changed nothing.
        seq: u64,
        /// The new grant, for a grant.
        grant: Option<Uuid>,
        /// For an annotation change, the annotation set and its version, or the one cleared
        /// with version 0; `None` if there was nothing to clear.
        #[serde(default)]
        annotation: Option<(AnnotationId, u64)>,
    },
    /// Another change got there first. `current` is the object now, if the user can view it,
    /// as JSON.
    Conflict {
        /// The object as it is now.
        current: Option<Box<scribant_model::Object>>,
    },
    /// The user may not do this: the verb they lack.
    Denied {
        /// The verb.
        verb: String,
    },
    /// The change broke the type's schema or lifecycle rules.
    Invalid {
        /// What is wrong.
        errors: Vec<String>,
    },
    /// The object does not exist, or the user cannot see it.
    NotFound,
    /// An app did the action. What it wrote is final once the cursor reaches `seq`.
    Acted {
        /// The sequence number at or above everything it wrote.
        seq: u64,
        /// What the app gave back, for its UI.
        data: Option<serde_json::Value>,
    },
    /// An app refused the action, in words, or because its manifest does not allow it.
    Refused {
        /// Why.
        reason: String,
    },
    /// Refused because an earlier change to the same object, which this one was built on, was
    /// refused. Decided on the client; never sent.
    Blocked {
        /// The refused mutation.
        by: Uuid,
    },
}

impl Outcome {
    /// Whether the server applied it.
    #[must_use]
    pub const fn is_committed(&self) -> bool {
        matches!(self, Self::Committed { .. } | Self::Acted { .. })
    }

    /// The sequence number at which it is final, if it was applied.
    #[must_use]
    pub const fn final_at(&self) -> Option<u64> {
        match self {
            Self::Committed { seq, .. } | Self::Acted { seq, .. } => Some(*seq),
            _ => None,
        }
    }
}
