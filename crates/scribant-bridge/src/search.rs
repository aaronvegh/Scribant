//! Search across every app, and Go To (spec 8.6, decisions 0035, 0078): a page of what
//! matches, the quick switcher's entries, and the user's saved and recent searches. The saved
//! and recent searches are read as live queries; here they are changed.

use scribant_client_core::Client;
use scribant_client_core::view::SearchQueryView;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// The largest page of search results the app is given: the most the server gives.
const MOST_HITS: u32 = scribant_client_core::search::MAX_LIMIT;

/// A request of Search's, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// A page of what matches a query that the user can view now, from the server. `after` is
    /// an earlier page's `next`.
    Search {
        account: String,
        query: SearchQueryView,
        #[serde(default)]
        after: u32,
    },
    /// Go To's entries for some words: the containers, people and saved searches on this
    /// device whose names match, then the titles the server finds, when online.
    Switcher {
        account: String,
        text: String,
    },
    /// Saves a search under a name, or renames and changes the saved search `saved`: its id.
    /// (A request's own `id` is its number.)
    SaveSearch {
        account: String,
        name: String,
        query: SearchQueryView,
        #[serde(default)]
        saved: Option<String>,
    },
    DeleteSavedSearch {
        account: String,
        saved: String,
    },
    /// Keeps a search the user ran among their recent ones, first.
    RememberSearch {
        account: String,
        query: SearchQueryView,
    },
    ClearRecentSearches {
        account: String,
    },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    matches!(
        op,
        "search"
            | "switcher"
            | "saveSearch"
            | "deleteSavedSearch"
            | "rememberSearch"
            | "clearRecentSearches"
    )
}

/// Answers one of these requests.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::Search {
            account: id,
            query,
            after,
        } => Ok(json!(account(&id)?.search(query, after, MOST_HITS).await?)),
        Request::Switcher { account: id, text } => Ok(json!(account(&id)?.switcher(&text).await?)),
        Request::SaveSearch {
            account: id,
            name,
            query,
            saved,
        } => Ok(json!(
            account(&id)?
                .save_search(saved.as_deref(), &name, query)
                .await?
        )),
        Request::DeleteSavedSearch { account: id, saved } => {
            account(&id)?.delete_saved_search(&saved).await?;
            Ok(Value::Null)
        }
        Request::RememberSearch { account: id, query } => {
            account(&id)?.remember_search(query).await?;
            Ok(Value::Null)
        }
        Request::ClearRecentSearches { account: id } => {
            account(&id)?.clear_recent_searches().await?;
            Ok(Value::Null)
        }
    }
}
