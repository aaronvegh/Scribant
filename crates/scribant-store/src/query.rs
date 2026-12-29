//! Queries over one type's objects by their indexed fields (spec 7.3, decision 0029).
//!
//! Every filter and sort uses a field stored in `object_fields` or an envelope column, so each
//! query is served by an index. Candidates are read in order, in pieces, and each is kept only
//! if `scribant-authz` lets the reader view it, as for listing a container. The cursor is the
//! sort value and id of the last candidate read, so a page never repeats or skips an object
//! that stays put.

use scribant_authz::CoreVerb;
use scribant_model::decimal::Decimal;
use scribant_model::query::{MAX_FILTERS, MAX_IN_VALUES, MAX_PAGE};
use scribant_model::schema::{FieldKind, TypeDecl};
use scribant_model::{FieldName, Filter, Object, OrderBy, Query, QueryCursor, QueryPage};
use serde_json::Value;
use sqlx::{Postgres, QueryBuilder, Row};
use time::format_description::well_known::Rfc3339;
use uuid::Uuid;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::feed::Reader;
use crate::objects::{decl_of, fetch};
use crate::rows::object_columns;

/// The typed column of `object_fields` a field's values are in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Text,
    Number,
    Boolean,
    Date,
    Time,
    Reference,
}

impl Column {
    const fn of(kind: &FieldKind) -> Option<Self> {
        Some(match kind {
            FieldKind::Text { .. } | FieldKind::Enum { .. } => Self::Text,
            FieldKind::Integer { .. } | FieldKind::Decimal { .. } | FieldKind::Duration { .. } => {
                Self::Number
            }
            FieldKind::Boolean => Self::Boolean,
            FieldKind::Date => Self::Date,
            FieldKind::DateTime => Self::Time,
            FieldKind::Ref { .. } | FieldKind::Principal | FieldKind::File => Self::Reference,
            FieldKind::Markdown { .. }
            | FieldKind::RichText { .. }
            | FieldKind::Tags { .. }
            | FieldKind::List { .. }
            | FieldKind::Record { .. } => return None,
        })
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Text => "text_value",
            Self::Number => "number",
            Self::Boolean => "bool_value",
            Self::Date => "date_value",
            Self::Time => "time_value",
            Self::Reference => "ref_value",
        }
    }

    const fn cast(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number => "numeric",
            Self::Boolean => "boolean",
            Self::Date => "date",
            Self::Time => "timestamptz",
            Self::Reference => "uuid",
        }
    }

    /// A body value as text PostgreSQL casts to this column's type, checked first so that a
    /// bad value is refused rather than failing in the database.
    fn bind_text(self, field: &FieldName, value: &Value) -> Result<String> {
        let bad = || refused(format!("`{value}` is not a value of field `{field}`"));
        match self {
            Self::Text => value.as_str().map(str::to_owned).ok_or_else(bad),
            Self::Number => match value {
                Value::Number(n) => Ok(n.to_string()),
                Value::String(s) => s.parse::<Decimal>().map(|_| s.clone()).map_err(|_| bad()),
                _ => Err(bad()),
            },
            Self::Boolean => value.as_bool().map(|b| b.to_string()).ok_or_else(bad),
            Self::Date => value
                .as_str()
                .filter(|s| {
                    time::Date::parse(
                        s,
                        &time::macros::format_description!("[year]-[month]-[day]"),
                    )
                    .is_ok()
                })
                .map(str::to_owned)
                .ok_or_else(bad),
            Self::Time => value
                .as_str()
                .filter(|s| time::OffsetDateTime::parse(s, &Rfc3339).is_ok())
                .map(str::to_owned)
                .ok_or_else(bad),
            Self::Reference => value
                .as_str()
                .filter(|s| Uuid::parse_str(s).is_ok())
                .map(str::to_owned)
                .ok_or_else(bad),
        }
    }
}

fn refused(message: String) -> StoreError {
    StoreError::QueryRefused(message)
}

/// The column holding an indexed field of `decl`.
fn column(decl: &TypeDecl, field: &FieldName) -> Result<Column> {
    let found = decl
        .fields
        .get(field)
        .ok_or_else(|| refused(format!("`{}` has no field `{field}`", decl.type_ref.name)))?;
    if !found.column {
        return Err(refused(format!(
            "`{field}` is not indexed: only fields with `column = true` can be queried"
        )));
    }
    Column::of(&found.kind).ok_or_else(|| refused(format!("`{field}` cannot be queried")))
}

/// Opens a condition on one indexed field: `EXISTS (... f.<column>`, for the caller to finish.
fn field_condition(sql: &mut QueryBuilder<Postgres>, field: &FieldName, col: Column) {
    sql.push(" AND EXISTS (SELECT 1 FROM object_fields f WHERE f.object_id = o.id AND f.field = ");
    sql.push_bind(field.as_str().to_owned());
    sql.push(" AND f.");
    sql.push(col.name());
}

fn push_value(sql: &mut QueryBuilder<Postgres>, text: String, col: Column) {
    sql.push_bind(text);
    sql.push("::");
    sql.push(col.cast());
}

/// The cursor's two parts: the last sort value read, as text, and the last id.
fn read_cursor(cursor: &QueryCursor) -> Result<(String, Uuid)> {
    serde_json::from_str(&cursor.0)
        .map_err(|_| refused("the cursor is not one a page returned".into()))
}

fn write_cursor(sort: &str, id: Uuid) -> Result<QueryCursor> {
    serde_json::to_string(&(sort, id))
        .map(QueryCursor)
        .map_err(|e| StoreError::Corrupt(e.to_string()))
}

/// The fixed parts of a query's SQL, from which each piece is read.
struct Plan<'a> {
    query: &'a Query,
    decl: &'a TypeDecl,
    /// The indexed field sorted by, with its column; `None` for an envelope column.
    sort_field: Option<&'a (String, Column)>,
    sort_cast: &'static str,
    actor: Uuid,
    principals: &'a [Uuid],
    /// The time access entries are checked at.
    now: time::OffsetDateTime,
}

impl Plan<'_> {
    /// The SQL for the next `piece` candidates after `after`, in order.
    fn sql(&self, after: Option<&(String, Uuid)>, piece: i64) -> Result<QueryBuilder<Postgres>> {
        let query = self.query;
        let mut sql = QueryBuilder::<Postgres>::new(
            "SELECT q.*, q.sort_value::text AS sort_key FROM (SELECT ",
        );
        sql.push(object_columns!());
        match (&query.order.by, self.sort_field) {
            (_, Some((field, col))) => {
                sql.push(", (SELECT s.");
                sql.push(col.name());
                sql.push(" FROM object_fields s WHERE s.object_id = o.id AND s.field = ");
                sql.push_bind(field.clone());
                sql.push(")");
            }
            (OrderBy::Modified, None) => {
                sql.push(", o.modified_at");
            }
            (_, None) => {
                sql.push(", o.created_at");
            }
        }
        sql.push(" AS sort_value FROM objects o WHERE o.type_name = ");
        sql.push_bind(query.type_name.as_str().to_owned());
        sql.push(" AND (o.state = 'live' OR (");
        sql.push_bind(query.include_trashed);
        sql.push(" AND o.state = 'trashed'))");
        // Only objects the reader might view: they own it, or hold an entry on its boundary.
        // `scribant-authz` then decides each one.
        sql.push(" AND (o.owner = ");
        sql.push_bind(self.actor);
        sql.push(" OR EXISTS (SELECT 1 FROM access_entries e WHERE e.boundary_id = o.acl_root AND e.principal_id = ANY(");
        sql.push_bind(self.principals.to_vec());
        sql.push(") AND (e.expires_at IS NULL OR e.expires_at > ");
        sql.push_bind(self.now);
        sql.push(")))");
        for filter in &query.filters {
            push_filter(&mut sql, self.decl, filter)?;
        }
        sql.push(") q WHERE q.sort_value IS NOT NULL");
        let (cmp, dir) = if query.order.descending {
            ("<", "DESC")
        } else {
            (">", "ASC")
        };
        if let Some((sort, id)) = after {
            sql.push(" AND (q.sort_value, q.id) ");
            sql.push(cmp);
            sql.push(" (");
            sql.push_bind(sort.clone());
            sql.push("::");
            sql.push(self.sort_cast);
            sql.push(", ");
            sql.push_bind(*id);
            sql.push(")");
        }
        sql.push(" ORDER BY q.sort_value ");
        sql.push(dir);
        sql.push(", q.id ");
        sql.push(dir);
        sql.push(" LIMIT ");
        sql.push_bind(piece);
        Ok(sql)
    }
}

impl Reader {
    /// Runs a query. See [`Store::query`].
    pub(crate) async fn query(&mut self, query: &Query) -> Result<QueryPage<Object>> {
        if query.limit == 0 || query.limit > MAX_PAGE {
            return Err(refused(format!("a page holds 1 to {MAX_PAGE} objects")));
        }
        if query.filters.len() > MAX_FILTERS {
            return Err(refused(format!("at most {MAX_FILTERS} filters")));
        }
        let decl = self
            .registry
            .latest(&query.type_name)
            .cloned()
            .ok_or_else(|| StoreError::UnknownType(query.type_name.to_string()))?;
        // A link filter names an object: it must be one the reader can view.
        for filter in &query.filters {
            if let Filter::LinksTo { target, .. } = filter {
                let object = fetch(&mut self.tx, *target).await?;
                let target_decl = decl_of(&self.registry, &object.type_ref)?;
                let access = self
                    .authz
                    .access_on(&mut self.tx, &object, &target_decl)
                    .await?;
                if !access.allows_core(CoreVerb::View) {
                    return Err(StoreError::NotFound(*target));
                }
            }
        }
        // What to sort by: an envelope column, or an indexed field's column.
        let sort_field = match &query.order.by {
            OrderBy::Created | OrderBy::Modified => None,
            OrderBy::Field(field) => Some((field.as_str().to_owned(), column(&decl, field)?)),
        };
        let sort_cast = sort_field
            .as_ref()
            .map_or("timestamptz", |(_, col)| col.cast());
        let mut after = query.after.as_ref().map(read_cursor).transpose()?;
        let want = usize::try_from(query.limit).unwrap_or(usize::MAX);
        // Read in pieces a little larger than the page, since some candidates may be refused.
        let piece = i64::from(query.limit).saturating_add(1).max(32);
        let principals = self.authz.principal_uuids();
        let mut visible: Vec<(Object, String)> = Vec::new();
        loop {
            let mut sql = Plan {
                query,
                decl: &decl,
                sort_field: sort_field.as_ref(),
                sort_cast,
                actor: self.ctx.actor().as_uuid(),
                principals: &principals,
                now: self.authz.now,
            }
            .sql(after.as_ref(), piece)?;
            let rows = sql.build().fetch_all(&mut *self.tx).await?;
            let exhausted = i64::try_from(rows.len()).unwrap_or(i64::MAX) < piece;
            let mut candidates = Vec::with_capacity(rows.len());
            for row in &rows {
                let object = crate::rows::object(row)?;
                let key: String = row.try_get("sort_key")?;
                after = Some((key.clone(), object.id.as_uuid()));
                candidates.push((object, key));
            }
            let mut allowed = self
                .access_among(candidates.iter().map(|(o, _)| o.clone()).collect())
                .await?;
            for (object, key) in candidates {
                // The object as the actor may see it, hidden fields included.
                if let Some((shown, _)) = allowed.remove(&object.id) {
                    visible.push((shown, key));
                    if visible.len() > want {
                        break;
                    }
                }
            }
            if exhausted || visible.len() > want {
                break;
            }
        }
        let next = if visible.len() > want {
            visible.truncate(want);
            let (last, key) = visible
                .last()
                .ok_or_else(|| StoreError::Corrupt("an empty full page".into()))?;
            Some(write_cursor(key, last.id.as_uuid())?)
        } else {
            None
        };
        Ok(QueryPage {
            items: visible.into_iter().map(|(o, _)| o).collect(),
            next,
        })
    }
}

fn push_filter(sql: &mut QueryBuilder<Postgres>, decl: &TypeDecl, filter: &Filter) -> Result<()> {
    match filter {
        Filter::Equals { field, value } => {
            let col = column(decl, field)?;
            let text = col.bind_text(field, value)?;
            field_condition(sql, field, col);
            sql.push(" = ");
            push_value(sql, text, col);
            sql.push(")");
        }
        Filter::In { field, values } => {
            if values.is_empty() || values.len() > MAX_IN_VALUES {
                return Err(refused(format!("`in` takes 1 to {MAX_IN_VALUES} values")));
            }
            let col = column(decl, field)?;
            let texts = values
                .iter()
                .map(|v| col.bind_text(field, v))
                .collect::<Result<Vec<_>>>()?;
            field_condition(sql, field, col);
            sql.push(" = ANY(");
            sql.push_bind(texts);
            sql.push("::");
            sql.push(col.cast());
            sql.push("[]))");
        }
        Filter::Range { field, min, max } => {
            if min.is_none() && max.is_none() {
                return Err(refused("a range needs a lowest or a highest value".into()));
            }
            let col = column(decl, field)?;
            if col == Column::Boolean || col == Column::Reference {
                return Err(refused(format!(
                    "`{field}` has no order to take a range of"
                )));
            }
            let min = min.as_ref().map(|v| col.bind_text(field, v)).transpose()?;
            let max = max.as_ref().map(|v| col.bind_text(field, v)).transpose()?;
            field_condition(sql, field, col);
            sql.push(" IS NOT NULL");
            if let Some(min) = min {
                sql.push(" AND f.");
                sql.push(col.name());
                sql.push(" >= ");
                push_value(sql, min, col);
            }
            if let Some(max) = max {
                sql.push(" AND f.");
                sql.push(col.name());
                sql.push(" <= ");
                push_value(sql, max, col);
            }
            sql.push(")");
        }
        Filter::Prefix { field, prefix } => {
            let col = column(decl, field)?;
            if col != Column::Text {
                return Err(refused(format!("`{field}` is not text")));
            }
            sql.push(" AND EXISTS (SELECT 1 FROM object_fields f WHERE f.object_id = o.id AND f.field = ");
            sql.push_bind(field.as_str().to_owned());
            sql.push(" AND starts_with(f.text_value, ");
            sql.push_bind(prefix.clone());
            sql.push("))");
        }
        Filter::Inside(container) => {
            // By equality, which can use an index under row-level security (decision 0185).
            sql.push(" AND o.id IN (SELECT object_id FROM object_ancestors WHERE ancestor_id = ");
            sql.push_bind(container.as_uuid());
            sql.push(")");
        }
        Filter::Lifecycle(state) => {
            sql.push(" AND o.lifecycle_state = ");
            sql.push_bind(state.clone());
        }
        Filter::Owner(owner) => {
            sql.push(" AND o.owner = ");
            sql.push_bind(owner.as_uuid());
        }
        Filter::LinksTo { target, link_type } => {
            sql.push(
                " AND EXISTS (SELECT 1 FROM links l WHERE l.source_id = o.id AND l.target_id = ",
            );
            sql.push_bind(target.as_uuid());
            if let Some(t) = link_type {
                sql.push(" AND l.link_type = ");
                sql.push_bind(t.as_str());
            }
            sql.push(")");
        }
    }
    Ok(())
}

impl Store {
    /// The objects of one type matching `query` that the actor can view, a page at a time
    /// (spec 7.3). Filters and sorting use only indexed fields and envelope columns.
    ///
    /// # Errors
    /// [`StoreError::QueryRefused`] if a filter names a field that is not indexed, or a value
    /// of the wrong kind, or the page size or cursor is not valid; [`StoreError::UnknownType`]
    /// for an unknown type; [`StoreError::NotFound`] if a link filter names an object the
    /// actor cannot view.
    #[tracing::instrument(skip(self, query), fields(org = %ctx.org(), type_name = %query.type_name))]
    pub async fn query(&self, ctx: &PermissionContext, query: &Query) -> Result<QueryPage<Object>> {
        let mut reader = self.reader(ctx).await?;
        let page = reader.query(query).await?;
        reader.finish().await?;
        Ok(page)
    }
}
