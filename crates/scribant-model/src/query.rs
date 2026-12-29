//! Queries over one type's objects by their indexed fields (spec 7.3, decision 0029).
//!
//! Filters use only fields stored as columns (`column = true`), so every query is served by an
//! index. There are no joins: related records are followed through links or reference fields,
//! one query at a time. Results are always filtered by what the reader may view, and come in
//! pages of at most [`MAX_PAGE`] with a cursor for the next. Full-text search arrives with
//! search (spec 4.15).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ids::{ObjectId, PrincipalId};
use crate::link::LinkType;
use crate::names::{FieldName, TypeName};

/// The most objects one page may hold (spec 7.9).
pub const MAX_PAGE: u32 = 500;

/// The most filters one query may have.
pub const MAX_FILTERS: usize = 16;

/// The most values an `In` filter may list.
pub const MAX_IN_VALUES: usize = 100;

/// A query over one type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Query {
    /// The type of the objects returned.
    pub type_name: TypeName,
    /// What every object returned matches.
    pub filters: Vec<Filter>,
    /// The order of the results.
    pub order: Order,
    /// Whether trashed objects are included; live ones always are.
    pub include_trashed: bool,
    /// Where the page starts: the cursor the previous page returned.
    pub after: Option<QueryCursor>,
    /// The most objects to return, 1 to [`MAX_PAGE`].
    pub limit: u32,
}

impl Query {
    /// A query for the first page of `type_name`'s objects, newest first.
    #[must_use]
    pub fn new(type_name: TypeName) -> Self {
        Self {
            type_name,
            filters: Vec::new(),
            order: Order {
                by: OrderBy::Created,
                descending: true,
            },
            include_trashed: false,
            after: None,
            limit: MAX_PAGE,
        }
    }

    /// The same query with another filter.
    #[must_use]
    pub fn filter(mut self, filter: Filter) -> Self {
        self.filters.push(filter);
        self
    }
}

/// What an object must match.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Filter {
    /// An indexed field equals a value.
    Equals {
        /// The field.
        field: FieldName,
        /// The value, as the body holds it.
        value: Value,
    },
    /// An indexed field equals one of the values.
    In {
        /// The field.
        field: FieldName,
        /// The values, at most [`MAX_IN_VALUES`].
        values: Vec<Value>,
    },
    /// An indexed field lies in a range, both ends included. A field that is not set never
    /// matches.
    Range {
        /// The field.
        field: FieldName,
        /// The lowest value, if any.
        min: Option<Value>,
        /// The highest value, if any.
        max: Option<Value>,
    },
    /// An indexed text field starts with a prefix.
    Prefix {
        /// The field.
        field: FieldName,
        /// The prefix.
        prefix: String,
    },
    /// The object is inside a container, at any depth.
    Inside(ObjectId),
    /// The object is in a lifecycle state.
    Lifecycle(String),
    /// The object is owned by someone.
    Owner(PrincipalId),
    /// The object links to another, with any link type or with one.
    LinksTo {
        /// The object linked to.
        target: ObjectId,
        /// The link type, if only one.
        link_type: Option<LinkType>,
    },
}

/// The order of results. Ties are broken by object id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    /// What to sort by.
    pub by: OrderBy,
    /// Largest first.
    pub descending: bool,
}

/// What results are sorted by.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "field", rename_all = "snake_case")]
pub enum OrderBy {
    /// When the object was created.
    Created,
    /// When it last changed.
    Modified,
    /// An indexed field. Objects without a value for it are left out.
    Field(FieldName),
}

/// Where the next page starts. Opaque: pass back what a page returned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QueryCursor(pub String);

/// One page of results.
#[derive(Debug, Clone, PartialEq)]
pub struct QueryPage<T> {
    /// The results, in order.
    pub items: Vec<T>,
    /// Where the next page starts, if there is one.
    pub next: Option<QueryCursor>,
}
