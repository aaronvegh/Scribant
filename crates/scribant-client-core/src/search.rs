//! Search on the client (spec 8.6, decision 0035).
//!
//! The server holds the index and decides what each person finds, so searching needs the
//! server. The quick switcher also matches what the device already holds, the user's spaces,
//! people and saved searches, so it works offline, and adds the server's title matches when
//! online. Saved and recent searches are the user's private annotations on the org root: they
//! go through the outbox and reach the user's other devices by sync.

use std::collections::HashSet;

use scribant_model::search::name_matches;
use scribant_model::{ObjectId, PrincipalId, State, builtin};
use scribant_proto::convert::{self as proto, len};
use scribant_proto::scribant_capnp::search_request;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::client::Account;
use crate::engine::Shared;
use crate::error::{ClientError, Result};
use crate::outbox::rfc3339;
use crate::view::{
    ObjectState, SavedSearchView, SearchHitView, SearchOrder, SearchPageView, SearchQueryView,
    SnippetSegmentView, SwitcherItemView, SwitcherKind,
};

/// The most results in one page, as the server allows.
pub const MAX_LIMIT: u32 = 50;

/// The most recent searches kept, as the kind allows.
pub const MAX_RECENT: usize = 20;

/// The most quick switcher entries.
pub const MAX_SWITCHER: usize = 20;

/// The most titles the quick switcher asks the server for.
const SWITCHER_FROM_SERVER: u32 = 10;

fn not_allowed(why: String) -> ClientError {
    ClientError::NotAllowed(why)
}

fn parse_object(id: &str) -> Result<ObjectId> {
    id.parse()
        .map_err(|_| not_allowed(format!("{id:?} is not an object id")))
}

fn parse_person(id: &str) -> Result<PrincipalId> {
    id.parse()
        .map_err(|_| not_allowed(format!("{id:?} is not a person id")))
}

fn parse_time(at: &str) -> Result<OffsetDateTime> {
    OffsetDateTime::parse(at, &Rfc3339)
        .map_err(|_| not_allowed(format!("{at:?} is not an RFC 3339 date and time")))
}

/// A query checked here, so that a mistake is reported as the user's, not the server's.
struct Checked {
    within: Option<ObjectId>,
    author: Option<PrincipalId>,
    modified_from: Option<OffsetDateTime>,
    modified_to: Option<OffsetDateTime>,
}

fn check(query: &SearchQueryView) -> Result<Checked> {
    for name in &query.types {
        name.parse::<scribant_model::TypeName>()
            .map_err(|_| not_allowed(format!("{name:?} is not a type")))?;
    }
    Ok(Checked {
        within: query.within.as_deref().map(parse_object).transpose()?,
        author: query.author.as_deref().map(parse_person).transpose()?,
        modified_from: query.modified_from.as_deref().map(parse_time).transpose()?,
        modified_to: query.modified_to.as_deref().map(parse_time).transpose()?,
    })
}

fn write_request(
    mut r: search_request::Builder<'_>,
    query: &SearchQueryView,
    checked: &Checked,
    titles_only: bool,
    after: u32,
    limit: u32,
) {
    r.set_text(query.text.as_str());
    {
        let mut types = r.reborrow().init_types(len(query.types.len()));
        for (i, t) in query.types.iter().enumerate() {
            types.set(len(i), t.as_str());
        }
    }
    if let Some(within) = checked.within {
        r.set_within(within.as_uuid().as_bytes());
    }
    if let Some(author) = checked.author {
        r.set_author(author.as_uuid().as_bytes());
    }
    if let Some(from) = checked.modified_from {
        r.set_modified_from(proto::micros(from));
    }
    if let Some(to) = checked.modified_to {
        r.set_modified_to(proto::micros(to));
    }
    r.set_has_attachment(query.has_attachment);
    {
        let mut states = r.reborrow().init_states(len(query.states.len()));
        for (i, s) in query.states.iter().enumerate() {
            states.set(len(i), s.as_str());
        }
    }
    r.set_include_trashed(query.include_trashed);
    r.set_titles_only(titles_only);
    r.set_order(match query.order {
        SearchOrder::Relevance => search_request::Order::Relevance,
        SearchOrder::Newest => search_request::Order::Newest,
    });
    r.set_after(after);
    r.set_limit(limit);
}

/// Asks the server.
async fn ask(
    shared: &Shared,
    query: &SearchQueryView,
    titles_only: bool,
    after: u32,
    limit: u32,
) -> Result<SearchPageView> {
    if !(1..=MAX_LIMIT).contains(&limit) {
        return Err(not_allowed(format!("a page has 1 to {MAX_LIMIT} results")));
    }
    let checked = check(query)?;
    let org = shared.record()?.org;
    let session = shared.session_online()?;
    let mut request = session.search_request();
    write_request(
        request.get().init_request(),
        query,
        &checked,
        titles_only,
        after,
        limit,
    );
    let response = request.send().promise.await?;
    let response = response.get()?;
    let mut hits = Vec::new();
    for hit in response.get_hits()? {
        let object = proto::read_object(org, hit.get_object()?)
            .map_err(|e| ClientError::Protocol(e.to_string()))?;
        let title = proto::optional_text(hit.get_title()?)
            .map_err(|e| ClientError::Protocol(e.to_string()))?;
        let mut snippet = Vec::new();
        for segment in hit.get_snippet()? {
            snippet.push(SnippetSegmentView {
                text: proto::text(segment.get_text()?)
                    .map_err(|e| ClientError::Protocol(e.to_string()))?,
                highlighted: segment.get_highlighted(),
            });
        }
        hits.push(SearchHitView {
            id: object.id.to_string(),
            type_name: object.type_ref.name.as_str().to_owned(),
            parent: object.parent.map(|p| p.to_string()),
            path: object.path.iter().map(ToString::to_string).collect(),
            title,
            snippet,
            state: match object.state {
                State::Live => ObjectState::Live,
                State::Trashed | State::Purged => ObjectState::Trashed,
            },
            lifecycle_state: object.lifecycle_state,
            created_by: object.created_by.to_string(),
            modified_at: rfc3339(object.modified_at),
            modified_by: object.modified_by.to_string(),
        });
    }
    Ok(SearchPageView {
        hits,
        next: response.get_more().then(|| response.get_next()),
    })
}

/// A query as a saved or recent search holds it: only what is set.
fn query_value(query: &SearchQueryView) -> Value {
    let mut v = Map::new();
    if !query.text.is_empty() {
        v.insert("text".into(), json!(query.text));
    }
    if !query.types.is_empty() {
        v.insert("types".into(), json!(query.types));
    }
    for (field, given) in [
        ("within", &query.within),
        ("author", &query.author),
        ("modified_from", &query.modified_from),
        ("modified_to", &query.modified_to),
    ] {
        if let Some(given) = given {
            v.insert(field.into(), json!(given));
        }
    }
    if query.has_attachment {
        v.insert("has_attachment".into(), json!(true));
    }
    if !query.states.is_empty() {
        v.insert("states".into(), json!(query.states));
    }
    if query.include_trashed {
        v.insert("include_trashed".into(), json!(true));
    }
    if query.order == SearchOrder::Newest {
        v.insert("order".into(), json!("newest"));
    }
    Value::Object(v)
}

/// A query from a saved or recent search. The server checked it when it was set.
fn query_of(value: &Value) -> SearchQueryView {
    let text = |f: &str| value.get(f).and_then(Value::as_str).map(str::to_owned);
    let list = |f: &str| -> Vec<String> {
        value
            .get(f)
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let flag = |f: &str| value.get(f).and_then(Value::as_bool).unwrap_or(false);
    SearchQueryView {
        text: text("text").unwrap_or_default(),
        types: list("types"),
        within: text("within"),
        author: text("author"),
        modified_from: text("modified_from"),
        modified_to: text("modified_to"),
        has_attachment: flag("has_attachment"),
        states: list("states"),
        include_trashed: flag("include_trashed"),
        order: if text("order").as_deref() == Some("newest") {
            SearchOrder::Newest
        } else {
            SearchOrder::Relevance
        },
    }
}

/// The user's annotations of `kind` on the org root, with whether each is pending.
fn on_root(shared: &Shared, kind: &str) -> Result<Vec<(String, Value, bool)>> {
    let Some(root) = crate::notifications::org_root(shared)? else {
        return Ok(Vec::new());
    };
    let user = shared.record()?.user;
    Ok(shared
        .with_store(|s| s.annotations_view(root, user))?
        .into_iter()
        .filter(|a| a.kind == kind && a.holder == Some(user.to_string()))
        .map(|a| (a.key, a.value, a.pending))
        .collect())
}

pub(crate) fn saved(shared: &Shared) -> Result<Vec<SavedSearchView>> {
    let mut found: Vec<SavedSearchView> = on_root(shared, builtin::saved_search().as_str())?
        .into_iter()
        .map(|(id, value, pending)| SavedSearchView {
            id,
            name: value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            query: value.get("query").map(query_of).unwrap_or_default(),
            pending,
        })
        .collect();
    found.sort_by_key(|s| s.name.to_lowercase());
    Ok(found)
}

pub(crate) fn recent(shared: &Shared) -> Result<Vec<SearchQueryView>> {
    Ok(on_root(shared, builtin::recent_searches().as_str())?
        .into_iter()
        .next()
        .and_then(|(_, value, _)| value.get("searches").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .map(query_of)
        .collect())
}

fn root_id(shared: &Shared) -> Result<String> {
    crate::notifications::org_root(shared)?
        .map(|r| r.to_string())
        .ok_or_else(|| not_allowed("the directory has not arrived yet".into()))
}

/// What the device holds that the switcher matches: the user's containers, people, and saved
/// searches.
fn switcher_local(shared: &Shared, text: &str) -> Result<Vec<SwitcherItemView>> {
    let mut items = Vec::new();
    if let Some(directory) = shared.with_store(|s| s.directory())? {
        let mut containers: Vec<_> = directory
            .navigation
            .iter()
            .filter(|e| e.parent.is_some() && name_matches(text, &e.name))
            .collect();
        containers.sort_by_key(|e| e.name.to_lowercase());
        items.extend(containers.into_iter().map(|e| SwitcherItemView {
            kind: SwitcherKind::Container,
            id: e.id.clone(),
            name: e.name.clone(),
            type_name: Some(e.type_name.clone()),
            parent: e.parent.clone(),
        }));
        let mut people: Vec<_> = directory
            .people
            .iter()
            .filter(|p| p.active && name_matches(text, &p.name))
            .collect();
        people.sort_by_key(|p| p.name.to_lowercase());
        items.extend(people.into_iter().map(|p| SwitcherItemView {
            kind: SwitcherKind::Person,
            id: p.id.clone(),
            name: p.name.clone(),
            type_name: None,
            parent: None,
        }));
    }
    items.extend(
        saved(shared)?
            .into_iter()
            .filter(|s| name_matches(text, &s.name))
            .map(|s| SwitcherItemView {
                kind: SwitcherKind::SavedSearch,
                id: s.id,
                name: s.name,
                type_name: None,
                parent: None,
            }),
    );
    Ok(items)
}

impl Account {
    /// A page of what matches `query` that the user can view now, from the server. Pass a
    /// page's `next` as `after` for the page after it.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] for an id, type or time that is not valid, or a limit
    /// outside 1 to [`MAX_LIMIT`]; [`ClientError::Network`] when offline;
    /// [`ClientError::Refused`] if the server refuses it, such as for too many words.
    pub async fn search(
        &self,
        query: SearchQueryView,
        after: u32,
        limit: u32,
    ) -> Result<SearchPageView> {
        self.handle
            .call_async(
                move |shared| async move { ask(&shared, &query, false, after, limit).await },
            )
            .await
    }

    /// The quick switcher's entries for `text` (spec 8.6): the user's containers, people and
    /// saved searches whose names match, from the device, then the titles the server finds,
    /// when online. Names match as search matches words: each word whole, the last as the
    /// start of a word, ignoring case and accents. Empty text has no entries.
    ///
    /// # Errors
    /// If the store cannot be read, the account is gone, or the server refuses.
    pub async fn switcher(&self, text: &str) -> Result<Vec<SwitcherItemView>> {
        if scribant_model::search::words(text).is_empty() {
            return Ok(Vec::new());
        }
        let text = text.to_owned();
        self.handle
            .call_async(move |shared| async move {
                let mut items = switcher_local(&shared, &text)?;
                items.truncate(MAX_SWITCHER);
                if items.len() < MAX_SWITCHER {
                    let query = SearchQueryView {
                        text: text.clone(),
                        ..SearchQueryView::default()
                    };
                    match ask(&shared, &query, true, 0, SWITCHER_FROM_SERVER).await {
                        Ok(page) => {
                            let known: HashSet<String> =
                                items.iter().map(|i| i.id.clone()).collect();
                            let found = page
                                .hits
                                .into_iter()
                                .filter(|h| !known.contains(&h.id))
                                .map(|h| SwitcherItemView {
                                    kind: SwitcherKind::Object,
                                    name: h.title.unwrap_or_default(),
                                    id: h.id,
                                    type_name: Some(h.type_name),
                                    parent: h.parent,
                                });
                            let room = MAX_SWITCHER - items.len();
                            items.extend(found.take(room));
                        }
                        // Offline, the switcher shows what the device holds.
                        Err(ClientError::Network(_)) => {}
                        Err(error) => return Err(error),
                    }
                }
                Ok(items)
            })
            .await
    }

    /// The user's saved searches, by name, with changes not yet final shown.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn saved_searches(&self) -> Result<Vec<SavedSearchView>> {
        self.handle.call(|shared| saved(shared)).await
    }

    /// Saves a search under `name`, replacing the saved search `id` if given, and returns its
    /// id.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] for an empty name, a query that is not valid, or before the
    /// directory has arrived; or as [`Account::annotate`]. The server refuses a search within
    /// something the user cannot view.
    pub async fn save_search(
        &self,
        id: Option<&str>,
        name: &str,
        query: SearchQueryView,
    ) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(not_allowed("a saved search needs a name".into()));
        }
        check(&query)?;
        let id = match id {
            Some(id) => id
                .parse::<uuid::Uuid>()
                .map_err(|_| not_allowed(format!("{id:?} is not a saved search's id")))?,
            None => uuid::Uuid::now_v7(),
        }
        .to_string();
        let root = self.handle.call(|shared| root_id(shared)).await?;
        self.annotate(
            &root,
            builtin::saved_search().as_str(),
            &id,
            json!({ "name": name, "query": query_value(&query) }),
        )
        .await?;
        Ok(id)
    }

    /// Deletes a saved search.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] before the directory has arrived; or as
    /// [`Account::clear_annotation`].
    pub async fn delete_saved_search(&self, id: &str) -> Result<()> {
        let root = self.handle.call(|shared| root_id(shared)).await?;
        self.clear_annotation(&root, builtin::saved_search().as_str(), id, None)
            .await
    }

    /// The user's recent searches, newest first.
    ///
    /// # Errors
    /// If the store cannot be read, or the account is gone.
    pub async fn recent_searches(&self) -> Result<Vec<SearchQueryView>> {
        self.handle.call(|shared| recent(shared)).await
    }

    /// Records a search the user ran: it goes first, any earlier copy of it goes, and only
    /// the newest [`MAX_RECENT`] are kept. A search with no words and no filters is not kept.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] for a query that is not valid, or before the directory has
    /// arrived; or as [`Account::annotate`].
    pub async fn remember_search(&self, query: SearchQueryView) -> Result<()> {
        check(&query)?;
        let value = query_value(&query);
        if value.as_object().is_some_and(Map::is_empty) {
            return Ok(());
        }
        let (root, mut searches) = self
            .handle
            .call(|shared| Ok((root_id(shared)?, recent(shared)?)))
            .await?;
        searches.retain(|q| query_value(q) != value);
        let mut kept = vec![value];
        kept.extend(searches.iter().map(query_value));
        kept.truncate(MAX_RECENT);
        self.annotate(
            &root,
            builtin::recent_searches().as_str(),
            "",
            json!({ "searches": kept }),
        )
        .await
    }

    /// Forgets the user's recent searches.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] before the directory has arrived; or as
    /// [`Account::clear_annotation`].
    pub async fn clear_recent_searches(&self) -> Result<()> {
        let root = self.handle.call(|shared| root_id(shared)).await?;
        self.clear_annotation(&root, builtin::recent_searches().as_str(), "", None)
            .await
    }
}
