//! Identities: orgs, objects, principals, grants, devices and mutations (spec 4.2, 4.8, 4.10,
//! 5.3, 5.7).

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// Wraps an existing UUID.
            #[must_use]
            pub const fn from_uuid(uuid: Uuid) -> Self {
                Self(uuid)
            }

            /// The underlying UUID.
            #[must_use]
            pub const fn as_uuid(&self) -> Uuid {
                self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl FromStr for $name {
            type Err = uuid::Error;

            fn from_str(s: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(s).map(Self)
            }
        }

        impl From<$name> for Uuid {
            fn from(id: $name) -> Uuid {
                id.0
            }
        }
    };
}

id_type!(
    /// An org: one tenant of an instance, with its own tree, people and keys.
    OrgId
);
id_type!(
    /// An object. `UUIDv7`: unique within the instance and ordered by creation time (spec 4.2).
    ObjectId
);
id_type!(
    /// Anything that can hold a grant: a user, a group or a plugin (spec 4.8).
    PrincipalId
);

id_type!(
    /// A grant: one principal, one role, one object (spec 4.10).
    GrantId
);

id_type!(
    /// An enrolled device: one key pair, belonging to one user (spec 2.3, 5.3).
    DeviceId
);

id_type!(
    /// A mutation, named by the client that sends it, so that a resend is recognised (spec 5.7).
    MutationId
);
id_type!(
    /// An annotation: a small record attached to an object (spec 8.1, decision 0028).
    AnnotationId
);

impl AnnotationId {
    /// A new annotation id.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

impl DeviceId {
    /// A new device id.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

impl MutationId {
    /// A new `UUIDv7` mutation id, as a client makes one.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

impl GrantId {
    /// A new grant id.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

impl ObjectId {
    /// A new `UUIDv7` object id. Clients generate the ids of the objects they create, so that
    /// offline creates work; the server checks them (spec 4.2, 5.7, decision 0010).
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }

    /// Whether this is a version 7 UUID, as every object id must be.
    #[must_use]
    pub fn is_v7(&self) -> bool {
        self.0.get_version_num() == 7
    }
}

impl OrgId {
    /// A new org id.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

impl PrincipalId {
    /// A new principal id.
    #[must_use]
    pub fn generate() -> Self {
        Self(Uuid::now_v7())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_ids_are_v7_and_ordered_by_creation() {
        let first = ObjectId::generate();
        let second = ObjectId::generate();
        assert_eq!(first.as_uuid().get_version_num(), 7);
        assert!(first < second);
    }

    #[test]
    fn ids_round_trip_through_strings() {
        let id = ObjectId::generate();
        assert_eq!(id.to_string().parse::<ObjectId>().unwrap(), id);
        assert!("not-a-uuid".parse::<ObjectId>().is_err());
    }
}
