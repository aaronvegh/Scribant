//! Search over RPC (spec 4.15, decision 0035). The request is network input: everything in it
//! is checked here or by `scribant-search` before it reaches the index.

use capnp::Error;
use scribant_model::{ObjectId, PrincipalId};
use scribant_proto::convert::{self as proto, len};
use scribant_proto::scribant_capnp::{search_hit, search_request};
use scribant_search::{MAX_FILTER_VALUES, Order, Page, Request, SearchError};

use super::convert::{bad, refused};

/// A search error, as the caller sees it. Failures of the server itself are logged and
/// reported without detail.
pub(crate) fn searched(error: SearchError) -> Error {
    match error {
        SearchError::Store(error) => refused(error),
        SearchError::Invalid(why) => Error::failed(format!("invalid search: {why}")),
        SearchError::NotMember => Error::disconnected("the session has ended".into()),
        error @ (SearchError::Index(_) | SearchError::Io(_)) => {
            tracing::error!(%error, "search failure");
            Error::failed("internal error".into())
        }
    }
}

fn texts(list: capnp::text_list::Reader<'_>) -> Result<Vec<String>, Error> {
    if list.len() as usize > MAX_FILTER_VALUES {
        return Err(Error::failed(format!(
            "invalid search: at most {MAX_FILTER_VALUES} types or states"
        )));
    }
    list.iter().map(|t| proto::text(t?).map_err(bad)).collect()
}

fn bound(micros: i64) -> Result<Option<time::OffsetDateTime>, Error> {
    if micros == 0 {
        Ok(None)
    } else {
        proto::from_micros(micros).map(Some).map_err(bad)
    }
}

/// Reads a request from the network.
pub(crate) fn read_request(r: search_request::Reader<'_>) -> Result<Request, Error> {
    let types = texts(r.get_types()?)?
        .into_iter()
        .map(|t| {
            t.parse()
                .map_err(|_| Error::failed(format!("invalid search: no type {t:?}")))
        })
        .collect::<Result<_, _>>()?;
    Ok(Request {
        text: proto::text(r.get_text()?).map_err(bad)?,
        types,
        within: proto::optional_uuid(r.get_within()?)
            .map_err(bad)?
            .map(ObjectId::from_uuid),
        author: proto::optional_uuid(r.get_author()?)
            .map_err(bad)?
            .map(PrincipalId::from_uuid),
        modified_from: bound(r.get_modified_from())?,
        modified_to: bound(r.get_modified_to())?,
        has_attachment: r.get_has_attachment(),
        states: texts(r.get_states()?)?,
        include_trashed: r.get_include_trashed(),
        titles_only: r.get_titles_only(),
        order: match r.get_order().map_err(|e| bad(e.into()))? {
            search_request::Order::Relevance => Order::Relevance,
            search_request::Order::Newest => Order::Newest,
        },
        after: r.get_after(),
        limit: r.get_limit(),
    })
}

/// Writes a page's hits; objects go without their bodies.
pub(crate) fn write_hits(
    mut hits: capnp::struct_list::Builder<'_, search_hit::Owned>,
    page: &Page,
) {
    for (i, hit) in page.hits.iter().enumerate() {
        let mut b = hits.reborrow().get(len(i));
        proto::write_object(b.reborrow().init_object(), &hit.object, 0);
        b.set_title(hit.title.as_deref().unwrap_or(""));
        let mut snippet = b.init_snippet(len(hit.snippet.len()));
        for (j, segment) in hit.snippet.iter().enumerate() {
            let mut s = snippet.reborrow().get(len(j));
            s.set_text(segment.text.as_str());
            s.set_highlighted(segment.highlighted);
        }
    }
}
