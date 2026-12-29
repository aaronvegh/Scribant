//! Verbs: the actions a role can allow (spec 4.9).

use std::fmt;
use std::str::FromStr;

use scribant_model::Verb;
use scribant_model::names::NameError;

/// The verbs every type has (spec 4.9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CoreVerb {
    /// See the object, its body, its history and the list of its children.
    View,
    /// Add comments and reactions.
    Comment,
    /// Change the body; add links from it; move it between lifecycle states (decision 0008).
    Edit,
    /// Create objects inside it.
    CreateChild,
    /// Add or remove grants on it, limited to roles the sharer holds.
    Share,
    /// Move it to the trash, and restore it; move it out of its container (spec 4.3).
    Delete,
    /// Change inheritance, classification and retention class.
    Manage,
}

impl CoreVerb {
    /// Every core verb, in the order of spec 4.9's table.
    pub const ALL: [Self; 7] = [
        Self::View,
        Self::Comment,
        Self::Edit,
        Self::CreateChild,
        Self::Share,
        Self::Delete,
        Self::Manage,
    ];

    /// The verb as written in manifests and the audit log.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::View => "view",
            Self::Comment => "comment",
            Self::Edit => "edit",
            Self::CreateChild => "create_child",
            Self::Share => "share",
            Self::Delete => "delete",
            Self::Manage => "manage",
        }
    }
}

/// An action a role can allow: a core verb, or a verb a type adds, such as `ticket.assign`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    /// A verb every type has.
    Core(CoreVerb),
    /// A verb a type declares (spec 4.4).
    Custom(Verb),
}

impl From<CoreVerb> for Action {
    fn from(verb: CoreVerb) -> Self {
        Self::Core(verb)
    }
}

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Core(v) => f.write_str(v.as_str()),
            Self::Custom(v) => f.write_str(v.as_str()),
        }
    }
}

impl FromStr for Action {
    type Err = NameError;

    /// A core verb by its name, or anything dotted as a custom verb.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        CoreVerb::ALL
            .into_iter()
            .find(|v| v.as_str() == s)
            .map_or_else(|| s.parse().map(Self::Custom), |v| Ok(Self::Core(v)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing() {
        assert_eq!("view".parse(), Ok(Action::Core(CoreVerb::View)));
        assert_eq!(
            "create_child".parse(),
            Ok(Action::Core(CoreVerb::CreateChild))
        );
        assert_eq!(
            "ticket.assign".parse::<Action>().map(|a| a.to_string()),
            Ok("ticket.assign".to_owned())
        );
        assert!("assign".parse::<Action>().is_err());
        assert!("View".parse::<Action>().is_err());
        for verb in CoreVerb::ALL {
            assert_eq!(verb.as_str().parse(), Ok(Action::Core(verb)));
        }
    }
}
