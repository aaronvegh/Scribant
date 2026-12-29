//! Queries, filtered by what the person searching can view (spec 4.15, 8.6, decision 0035).
//!
//! A query runs in two steps, and only the second decides:
//!
//! 1. The index narrows: documents that match the words and filters, under a boundary where
//!    the person holds an entry, owned by them, or the org's root. This uses the person's
//!    entries as they are now in PostgreSQL, so a grant removed a moment ago narrows at once.
//! 2. The store decides: of those candidates, the objects the person can view now, as
//!    `scribant-authz` says, read as they are now. Each is then checked against the request
//!    again, as it is now: its words, its state, its place and the other filters. Anything
//!    the index holds out of date (a move, a grant, an edit or a trashing it has not caught up
//!    with) is dropped here, never shown. An index behind can miss a result; it cannot show a
//!    wrong one.
//!
//! Snippets are cut from the object's text as the store reads it now, never from the index.

use std::collections::BTreeSet;
use std::ops::Bound;

use scribant_model::{Object, ObjectId, PrincipalId, State, TypeName};
use scribant_store::{PermissionContext, SearchHit, SearchScope, Store};
use tantivy::collector::TopDocs;
use tantivy::query::{
    AllQuery, BooleanQuery, BoostQuery, FuzzyTermQuery, Occur, Query, RangeQuery, TermQuery,
    TermSetQuery,
};
use tantivy::schema::{IndexRecordOption, Value as _};
use tantivy::snippet::SnippetGenerator;
use tantivy::tokenizer::TextAnalyzer;
use tantivy::{DocAddress, Order as TantivyOrder, Searcher, TantivyDocument, Term};
use time::OffsetDateTime;

use crate::index::OrgIndex;
use crate::schema::{Fields, date};
use crate::{Result, SearchError};

/// The longest text searched for, in characters.
pub const MAX_TEXT_CHARS: usize = 500;
/// The most words searched for.
pub const MAX_WORDS: usize = 32;
/// The most types, or lifecycle states, filtered on.
pub const MAX_FILTER_VALUES: usize = 32;
/// The most results in one page.
pub const MAX_LIMIT: u32 = 50;
/// The longest snippet, in characters.
const SNIPPET_CHARS: usize = 200;
/// A title's weight against the rest of the text.
const TITLE_BOOST: f32 = 3.0;
/// Candidates read from the index for each result wanted, to allow for some dropped.
const CANDIDATES_PER_RESULT: u32 = 2;

/// How results are ordered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
    /// Best match first.
    #[default]
    Relevance,
    /// Most recently changed first.
    Newest,
}

/// A search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    /// Words, all of which must match a title or text; the last may be the start of a word.
    /// Empty matches everything the filters allow.
    pub text: String,
    /// Only these types, if any.
    pub types: Vec<TypeName>,
    /// Only objects below this one, such as a space or channel.
    pub within: Option<ObjectId>,
    /// Only objects created by this person.
    pub author: Option<PrincipalId>,
    /// Only objects changed at or after this moment.
    pub modified_from: Option<OffsetDateTime>,
    /// Only objects changed before this moment.
    pub modified_to: Option<OffsetDateTime>,
    /// Only objects with attachments.
    pub has_attachment: bool,
    /// Only objects in one of these lifecycle states, if any.
    pub states: Vec<String>,
    /// Include objects in the trash.
    pub include_trashed: bool,
    /// Match words in titles only, as the quick switcher does.
    pub titles_only: bool,
    /// The order.
    pub order: Order,
    /// Where the page starts: 0, or a previous page's `next`.
    pub after: u32,
    /// The most results wanted, 1 to [`MAX_LIMIT`].
    pub limit: u32,
}

/// A part of a snippet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// The text.
    pub text: String,
    /// Whether it matched.
    pub highlighted: bool,
}

/// One result.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    /// The object, as the person may see it now.
    pub object: Object,
    /// Its title, if it has one.
    pub title: Option<String>,
    /// Where its text matched, if it did.
    pub snippet: Vec<Segment>,
}

/// A page of results.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// The results.
    pub hits: Vec<Hit>,
    /// Where the next page starts, if there may be more.
    pub next: Option<u32>,
}

impl Request {
    /// Refuses a request too large to run.
    pub(crate) fn check(&self) -> Result<()> {
        let refuse = |why: String| Err(SearchError::Invalid(why));
        if self.text.chars().count() > MAX_TEXT_CHARS {
            return refuse(format!("the text has at most {MAX_TEXT_CHARS} characters"));
        }
        if self.types.len() > MAX_FILTER_VALUES || self.states.len() > MAX_FILTER_VALUES {
            return refuse(format!("at most {MAX_FILTER_VALUES} types or states"));
        }
        if !(1..=MAX_LIMIT).contains(&self.limit) {
            return refuse(format!("a page has 1 to {MAX_LIMIT} results"));
        }
        if let (Some(from), Some(to)) = (self.modified_from, self.modified_to)
            && from > to
        {
            return refuse("the date range ends before it starts".into());
        }
        Ok(())
    }
}

/// The words of `text`, as the index splits them.
fn words(index: &OrgIndex, text: &str) -> Result<Vec<String>> {
    let mut analyzer = index.index().tokenizer_for_field(index.fields.title)?;
    let mut stream = analyzer.token_stream(text);
    let mut words = Vec::new();
    while stream.advance() {
        words.push(stream.token().text.clone());
    }
    if words.len() > MAX_WORDS {
        return Err(SearchError::Invalid(format!("at most {MAX_WORDS} words")));
    }
    Ok(words)
}

/// Whether `hit`, as it is now, still matches `request`: the index may be behind.
fn matches_now(
    request: &Request,
    words: &[String],
    analyzer: &mut TextAnalyzer,
    hit: &SearchHit,
) -> bool {
    let object = &hit.object;
    let state = match object.state {
        State::Live => true,
        State::Trashed => request.include_trashed,
        State::Purged => false,
    };
    let modified = object.modified_at;
    let filters = state
        && (request.types.is_empty() || request.types.contains(&object.type_ref.name))
        && request.within.is_none_or(|w| object.path.contains(&w))
        && request.author.is_none_or(|a| object.created_by == a)
        && request.modified_from.is_none_or(|from| modified >= from)
        && request.modified_to.is_none_or(|to| modified < to)
        && (!request.has_attachment || hit.has_attachment)
        && (request.states.is_empty()
            || object
                .lifecycle_state
                .as_ref()
                .is_some_and(|s| request.states.contains(s)));
    if !filters {
        return false;
    }
    let Some((last, rest)) = words.split_last() else {
        return true;
    };
    let mut tokens = BTreeSet::new();
    let mut read = |text: &str| {
        let mut stream = analyzer.token_stream(text);
        while stream.advance() {
            tokens.insert(stream.token().text.clone());
        }
    };
    if let Some(title) = &hit.found.title {
        read(title);
    }
    if !request.titles_only {
        read(&hit.found.text);
    }
    rest.iter().all(|w| tokens.contains(w))
        && tokens
            .range::<String, _>(last..)
            .next()
            .is_some_and(|t| t.starts_with(last.as_str()))
}

fn term(field: tantivy::schema::Field, text: &str) -> Box<dyn Query> {
    Box::new(TermQuery::new(
        Term::from_field_text(field, text),
        IndexRecordOption::WithFreqs,
    ))
}

fn flag(field: tantivy::schema::Field, value: bool) -> Box<dyn Query> {
    Box::new(TermQuery::new(
        Term::from_field_u64(field, u64::from(value)),
        IndexRecordOption::Basic,
    ))
}

/// The query for the words: each must match; the last may be the start of a word. Also the
/// query for highlighting, of the whole words in the text.
fn word_queries(
    fields: &Fields,
    words: &[String],
    titles_only: bool,
) -> (Box<dyn Query>, Option<Box<dyn Query>>) {
    if words.is_empty() {
        return (Box::new(AllQuery), None);
    }
    let mut each = Vec::new();
    let mut highlight = Vec::new();
    for (i, word) in words.iter().enumerate() {
        let last = i + 1 == words.len();
        let mut alternatives: Vec<(Occur, Box<dyn Query>)> = vec![(
            Occur::Should,
            Box::new(BoostQuery::new(term(fields.title, word), TITLE_BOOST)),
        )];
        if last {
            alternatives.push((
                Occur::Should,
                Box::new(BoostQuery::new(
                    Box::new(FuzzyTermQuery::new_prefix(
                        Term::from_field_text(fields.title, word),
                        0,
                        true,
                    )),
                    TITLE_BOOST,
                )),
            ));
        }
        if !titles_only {
            alternatives.push((Occur::Should, term(fields.text, word)));
            if last {
                alternatives.push((
                    Occur::Should,
                    Box::new(FuzzyTermQuery::new_prefix(
                        Term::from_field_text(fields.text, word),
                        0,
                        true,
                    )),
                ));
            }
            highlight.push((Occur::Should, term(fields.text, word)));
        }
        each.push((
            Occur::Must,
            Box::new(BooleanQuery::new(alternatives)) as Box<dyn Query>,
        ));
    }
    let highlight =
        (!highlight.is_empty()).then(|| Box::new(BooleanQuery::new(highlight)) as Box<dyn Query>);
    (Box::new(BooleanQuery::new(each)), highlight)
}

/// The whole query: the words, the filters, and what the person may find.
fn build(
    fields: &Fields,
    request: &Request,
    words: &[String],
    scope: &SearchScope,
) -> (Box<dyn Query>, Option<Box<dyn Query>>) {
    let (matching, highlight) = word_queries(fields, words, request.titles_only);
    let mut must: Vec<(Occur, Box<dyn Query>)> = vec![(Occur::Must, matching)];
    // What the person may find. The store decides afterwards; this only narrows.
    let mut reach: Vec<(Occur, Box<dyn Query>)> = vec![
        (Occur::Should, term(fields.owner, &scope.owner.to_string())),
        (Occur::Should, flag(fields.is_root, true)),
    ];
    if !scope.boundaries.is_empty() {
        reach.push((
            Occur::Should,
            Box::new(TermSetQuery::new(
                scope
                    .boundaries
                    .iter()
                    .map(|b| Term::from_field_text(fields.acl_root, &b.to_string())),
            )),
        ));
    }
    must.push((Occur::Must, Box::new(BooleanQuery::new(reach))));
    if !request.types.is_empty() {
        must.push((
            Occur::Must,
            Box::new(TermSetQuery::new(
                request
                    .types
                    .iter()
                    .map(|t| Term::from_field_text(fields.type_name, t.as_str())),
            )),
        ));
    }
    if let Some(within) = request.within {
        must.push((Occur::Must, term(fields.path, &within.to_string())));
    }
    if let Some(author) = request.author {
        must.push((Occur::Must, term(fields.author, &author.to_string())));
    }
    if request.modified_from.is_some() || request.modified_to.is_some() {
        let bound = |at: Option<OffsetDateTime>, inclusive: bool| match at {
            None => Bound::Unbounded,
            Some(at) => {
                let t = Term::from_field_date(fields.modified, date(at));
                if inclusive {
                    Bound::Included(t)
                } else {
                    Bound::Excluded(t)
                }
            }
        };
        must.push((
            Occur::Must,
            Box::new(RangeQuery::new(
                bound(request.modified_from, true),
                bound(request.modified_to, false),
            )),
        ));
    }
    if request.has_attachment {
        must.push((Occur::Must, flag(fields.attachment, true)));
    }
    if !request.states.is_empty() {
        must.push((
            Occur::Must,
            Box::new(TermSetQuery::new(
                request
                    .states
                    .iter()
                    .map(|s| Term::from_field_text(fields.lifecycle, s)),
            )),
        ));
    }
    if !request.include_trashed {
        must.push((Occur::Must, flag(fields.trashed, false)));
    }
    (Box::new(BooleanQuery::new(must)), highlight)
}

/// The ids of up to `count` candidates from `offset`, in order.
fn candidates(
    searcher: &Searcher,
    fields: &Fields,
    query: &dyn Query,
    order: Order,
    offset: u32,
    count: u32,
) -> Result<Vec<ObjectId>> {
    let top = TopDocs::with_limit(count as usize).and_offset(offset as usize);
    let addresses: Vec<DocAddress> = match order {
        Order::Relevance => searcher
            .search(query, &top.order_by_score())?
            .into_iter()
            .map(|(_, a)| a)
            .collect(),
        Order::Newest => searcher
            .search(
                query,
                &top.order_by_fast_field::<tantivy::DateTime>("modified", TantivyOrder::Desc),
            )?
            .into_iter()
            .map(|(_, a)| a)
            .collect(),
    };
    let mut ids = Vec::with_capacity(addresses.len());
    for address in addresses {
        let doc: TantivyDocument = searcher.doc(address)?;
        let id = doc
            .get_first(fields.id)
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| SearchError::Io("a document without an id".into()))?;
        ids.push(id);
    }
    Ok(ids)
}

/// The part of `text` to show, with what matched marked as the search matched it: each word
/// whole, and the last as the start of one. The part is the best the index's whole words find,
/// or failing that, as when only the start of a word was typed, the part around the first
/// match. Never nothing, when there is text.
fn snippet(
    generator: Option<&SnippetGenerator>,
    analyzer: &mut TextAnalyzer,
    words: &[String],
    text: &str,
) -> Vec<Segment> {
    let Some(generator) = generator else {
        return Vec::new();
    };
    let found = generator.snippet(text);
    let fragment = found.fragment();
    if fragment.is_empty() {
        return matched_part(analyzer, words, text);
    }
    segments(fragment, matches(analyzer, words, fragment).into_iter())
}

/// Where in `text` its words match the search's.
fn matches(
    analyzer: &mut TextAnalyzer,
    words: &[String],
    text: &str,
) -> Vec<std::ops::Range<usize>> {
    let Some((last, rest)) = words.split_last() else {
        return Vec::new();
    };
    let mut matched = Vec::new();
    let mut stream = analyzer.token_stream(text);
    while stream.advance() {
        let token = stream.token();
        if token.text.starts_with(last.as_str()) || rest.contains(&token.text) {
            matched.push(token.offset_from..token.offset_to);
        }
    }
    matched
}

/// `fragment` in parts, those in `ranges` marked.
fn segments(fragment: &str, ranges: impl Iterator<Item = std::ops::Range<usize>>) -> Vec<Segment> {
    let mut segments = Vec::new();
    let mut at = 0;
    for range in ranges {
        if range.start > at
            && let Some(plain) = fragment.get(at..range.start)
        {
            segments.push(Segment {
                text: plain.to_owned(),
                highlighted: false,
            });
        }
        if let Some(matched) = fragment.get(range.clone()) {
            segments.push(Segment {
                text: matched.to_owned(),
                highlighted: true,
            });
        }
        at = range.end;
    }
    if let Some(rest) = fragment.get(at..)
        && !rest.is_empty()
    {
        segments.push(Segment {
            text: rest.to_owned(),
            highlighted: false,
        });
    }
    segments
}

/// How much of the text before the first match the snippet shows, in characters.
const LEAD_CHARS: usize = 40;

/// The part of `text` around the first of its words that matches the search's, each match
/// marked; the start of the text when none does, as when the title matched.
fn matched_part(analyzer: &mut TextAnalyzer, words: &[String], text: &str) -> Vec<Segment> {
    let matched = matches(analyzer, words, text);
    // A few words before the first match, from a word's start.
    let first = matched.first().map_or(0, |r| r.start);
    let lead = text[..first]
        .char_indices()
        .rev()
        .nth(LEAD_CHARS)
        .map_or(0, |(i, _)| i);
    let start = if lead == 0 {
        0
    } else {
        text[lead..first]
            .char_indices()
            .find(|(_, c)| c.is_whitespace())
            .map_or(lead, |(i, c)| lead + i + c.len_utf8())
    };
    let end = text[start..]
        .char_indices()
        .nth(SNIPPET_CHARS)
        .map_or(text.len(), |(i, _)| start + i);
    let fragment = text[start..end].trim_end();
    segments(
        fragment,
        matched
            .into_iter()
            .filter(|r| r.start >= start && r.end <= start + fragment.len())
            .map(|r| r.start - start..r.end - start),
    )
}

/// Runs `request` for `ctx`'s user on `index`.
pub(crate) async fn run(
    store: &Store,
    index: &OrgIndex,
    ctx: &PermissionContext,
    request: &Request,
) -> Result<Page> {
    request.check()?;
    let words = words(index, &request.text)?;
    let mut analyzer = index.index().tokenizer_for_field(index.fields.title)?;
    let mut reader = store.reader(ctx).await?;
    if !reader.active() {
        reader.finish().await?;
        return Err(SearchError::NotMember);
    }
    let scope = reader.search_scope().await?;
    let (query, highlight) = build(&index.fields, request, &words, &scope);
    let searcher = index.searcher();
    let generator = match &highlight {
        Some(q) => {
            let mut g = SnippetGenerator::create(&searcher, q.as_ref(), index.fields.text)?;
            g.set_max_num_chars(SNIPPET_CHARS);
            Some(g)
        }
        None => None,
    };
    let batch = request.limit * CANDIDATES_PER_RESULT;
    let query: std::sync::Arc<dyn Query> = std::sync::Arc::from(query);
    let mut offset = request.after;
    let mut hits = Vec::new();
    // Whether the index may hold more candidates past `offset`.
    let mut more = true;
    while hits.len() < request.limit as usize && more {
        let (searcher, fields, query, order) = (
            searcher.clone(),
            index.fields,
            std::sync::Arc::clone(&query),
            request.order,
        );
        let ids = tokio::task::spawn_blocking(move || {
            candidates(&searcher, &fields, query.as_ref(), order, offset, batch)
        })
        .await
        .map_err(|e| SearchError::Io(format!("the search task: {e}")))??;
        let full = ids.len() == batch as usize;
        let read = ids.len();
        let mut found = reader.search_hits(&ids).await?;
        let mut used = 0;
        for id in ids {
            used += 1;
            if let Some(hit) = found.remove(&id)
                && matches_now(request, &words, &mut analyzer, &hit)
            {
                hits.push(Hit {
                    snippet: snippet(generator.as_ref(), &mut analyzer, &words, &hit.found.text),
                    title: hit.found.title,
                    object: hit.object,
                });
                if hits.len() == request.limit as usize {
                    break;
                }
            }
        }
        offset += u32::try_from(used).unwrap_or(u32::MAX);
        more = full || used < read;
    }
    reader.finish().await?;
    Ok(Page {
        hits,
        next: more.then_some(offset),
    })
}

#[cfg(test)]
mod tests {
    use tantivy::tokenizer::{AsciiFoldingFilter, LowerCaser, SimpleTokenizer};

    use super::*;

    fn analyzer() -> TextAnalyzer {
        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(LowerCaser)
            .filter(AsciiFoldingFilter)
            .build()
    }

    fn shown(words: &[&str], text: &str) -> (String, Vec<String>) {
        let words: Vec<String> = words.iter().map(|w| (*w).to_owned()).collect();
        let parts = matched_part(&mut analyzer(), &words, text);
        let marked = parts
            .iter()
            .filter(|p| p.highlighted)
            .map(|p| p.text.clone())
            .collect();
        (parts.into_iter().map(|p| p.text).collect(), marked)
    }

    #[test]
    fn the_part_shown_is_around_the_first_word_begun() {
        // Far into the text: a few words before it, from a word's start, whatever the space.
        let text = format!("{}\u{a0}then the Dispatches went out", "word ".repeat(60));
        let (part, marked) = shown(&["dispatch"], &text);
        assert!(part.ends_with("then the Dispatches went out"), "{part}");
        assert!(part.starts_with("word "), "{part}");
        assert!(part.chars().count() < 60, "{part}");
        assert_eq!(marked, ["Dispatches"]);
        // Accents and case are matched as the index matches them; only the last word is begun.
        let (_, marked) = shown(&["cafe", "fri"], "Café Friday, café friend, cafeteria");
        assert_eq!(marked, ["Café", "Friday", "café", "friend"]);
        // Nothing in the text matched: its start.
        let (part, marked) = shown(&["zebra"], "Plain words");
        assert_eq!((part.as_str(), marked.len()), ("Plain words", 0));
    }
}
