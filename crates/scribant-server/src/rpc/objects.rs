//! Objects: get, list, mutate, history, large bodies and grants (spec 5.5, 5.7, 4.10).

use std::rc::Rc;

use capnp::Error;
use scribant_proto::convert::{self, BODY_CHUNK_BYTES, BODY_INLINE_BYTES, len, micros};
use scribant_proto::scribant_capnp::objects;
use scribant_store::{Grant, MAX_BATCH, PermissionContext};

use super::Conn;
use super::convert::{object_id, principal_id, read_mutation, refused, write_result};

/// The most children one `list` call returns.
const PAGE: u32 = 200;
/// A page of children with everything below each, as `list` gives with `deep`: fewer, since
/// each may bring a thread (decision 0054).
const DEEP_PAGE: u32 = 50;

/// The most types Shared with me is asked for at once.
const MAX_SHARED_TYPES: usize = 16;

pub(crate) struct ObjectsImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
}

impl ObjectsImpl {
    pub(crate) const fn new(conn: Rc<Conn>, ctx: PermissionContext) -> Self {
        Self { conn, ctx }
    }
}

impl objects::Server for ObjectsImpl {
    async fn get(
        self: Rc<Self>,
        params: objects::GetParams,
        mut results: objects::GetResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = object_id(params.get()?.get_id()?)?;
        let object = self
            .conn
            .shared
            .store
            .get(&self.ctx, id)
            .await
            .map_err(refused)?;
        convert::write_object(results.get().init_object(), &object, BODY_CHUNK_BYTES);
        Ok(())
    }

    async fn list(
        self: Rc<Self>,
        params: objects::ListParams,
        mut results: objects::ListResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let parent = object_id(params.get_parent()?)?;
        let cursor = |data| {
            convert::optional_uuid(data)
                .map_err(super::convert::bad)
                .map(|id| id.map(scribant_model::ObjectId::from_uuid))
        };
        let store = &self.conn.shared.store;
        let trashed = params.get_include_trashed();
        let deep = params.get_deep();
        let size = if deep { DEEP_PAGE } else { PAGE };
        let (mut page, more) = if params.get_older() {
            let before = cursor(params.get_before()?)?;
            store
                .children_before(&self.ctx, parent, trashed, before, size)
                .await
        } else {
            let after = cursor(params.get_after()?)?;
            store
                .children_page(&self.ctx, parent, trashed, after, Some(size))
                .await
        }
        .map_err(refused)?;
        if deep {
            let children: Vec<_> = page.iter().map(|o| o.id).collect();
            let mut below = store
                .below_all(&self.ctx, &children)
                .await
                .map_err(refused)?;
            below.retain(|o| trashed || o.state == scribant_model::State::Live);
            page.extend(below);
        }
        let annotations = if params.get_with_annotations() {
            let ids: Vec<_> = page.iter().map(|o| o.id).collect();
            store
                .annotations_on_all(&self.ctx, &ids)
                .await
                .map_err(refused)?
        } else {
            Vec::new()
        };
        let mut r = results.get();
        r.set_more(more);
        let mut list = r.reborrow().init_objects(len(page.len()));
        for (i, object) in page.iter().enumerate() {
            convert::write_object(list.reborrow().get(len(i)), object, BODY_INLINE_BYTES);
        }
        let mut list = r.init_annotations(len(annotations.len()));
        for (i, annotation) in annotations.iter().enumerate() {
            convert::write_annotation(list.reborrow().get(len(i)), annotation);
        }
        Ok(())
    }

    async fn mutate(
        self: Rc<Self>,
        params: objects::MutateParams,
        mut results: objects::MutateResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let batch = params.get()?.get_batch()?;
        if batch.len() as usize > MAX_BATCH {
            return Err(Error::failed(format!(
                "a batch holds at most {MAX_BATCH} mutations"
            )));
        }
        let mut mutations = Vec::with_capacity(batch.len() as usize);
        for m in batch {
            mutations.push(read_mutation(m)?);
        }
        let done = self
            .conn
            .shared
            .store
            .mutate(&self.ctx, mutations)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_results(len(done.len()));
        for (i, result) in done.iter().enumerate() {
            write_result(list.reborrow().get(len(i)), result);
        }
        Ok(())
    }

    async fn history(
        self: Rc<Self>,
        params: objects::HistoryParams,
        mut results: objects::HistoryResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = object_id(params.get()?.get_id()?)?;
        let versions = self
            .conn
            .shared
            .store
            .history_entries(&self.ctx, id)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_versions(len(versions.len()));
        for (i, entry) in versions.iter().enumerate() {
            let mut v = list.reborrow().get(len(i));
            v.set_version(entry.version);
            v.set_change(entry.change.as_str());
            v.set_changes(entry.changes.to_string().as_str());
            v.set_at(scribant_proto::convert::micros(entry.at));
            v.set_by(entry.by.as_uuid().as_bytes());
        }
        Ok(())
    }

    async fn read_body(
        self: Rc<Self>,
        params: objects::ReadBodyParams,
        mut results: objects::ReadBodyResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let id = object_id(params.get_id()?)?;
        let object = self
            .conn
            .shared
            .store
            .get(&self.ctx, id)
            .await
            .map_err(refused)?;
        if object.version != params.get_version() {
            return Err(Error::failed(format!(
                "object {id} is now at version {}",
                object.version
            )));
        }
        let body = object.body.to_string().into_bytes();
        let start = usize::try_from(params.get_offset())
            .unwrap_or(usize::MAX)
            .min(body.len());
        let end = start.saturating_add(BODY_CHUNK_BYTES).min(body.len());
        let mut r = results.get();
        r.set_chunk(&body[start..end]);
        r.set_total(u64::try_from(body.len()).unwrap_or(u64::MAX));
        Ok(())
    }

    async fn access(
        self: Rc<Self>,
        params: objects::AccessParams,
        mut results: objects::AccessResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = object_id(params.get()?.get_id()?)?;
        let grants = self
            .conn
            .shared
            .store
            .who_has_access(&self.ctx, id)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_grants(len(grants.len()));
        for (i, (g, capped)) in grants.iter().enumerate() {
            let mut entry = list.reborrow().get(len(i));
            entry.set_capped(*capped);
            write_grant(entry.init_grant(), g);
        }
        Ok(())
    }

    async fn shared(
        self: Rc<Self>,
        params: objects::SharedParams,
        mut results: objects::SharedResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let names = params.get_types()?;
        if names.len() as usize > MAX_SHARED_TYPES {
            return Err(Error::failed(format!(
                "malformed request: at most {MAX_SHARED_TYPES} types"
            )));
        }
        let mut types = Vec::new();
        for name in names {
            let name = convert::text(name?).map_err(super::convert::bad)?;
            types.push(
                name.parse()
                    .map_err(|_| Error::failed(format!("malformed request: no type {name:?}")))?,
            );
        }
        let after = convert::optional_uuid(params.get_after()?)
            .map_err(super::convert::bad)?
            .map(scribant_model::ObjectId::from_uuid);
        let (page, more) = self
            .conn
            .shared
            .store
            .shared_with_me(&self.ctx, &types, after, scribant_store::SHARED_PAGE)
            .await
            .map_err(refused)?;
        let mut r = results.get();
        r.set_more(more);
        let mut list = r.init_objects(len(page.len()));
        for (i, object) in page.iter().enumerate() {
            convert::write_object(list.reborrow().get(len(i)), object, BODY_INLINE_BYTES);
        }
        Ok(())
    }

    async fn grants(
        self: Rc<Self>,
        params: objects::GrantsParams,
        mut results: objects::GrantsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = object_id(params.get()?.get_id()?)?;
        let grants = self
            .conn
            .shared
            .store
            .grants_on(&self.ctx, id)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_grants(len(grants.len()));
        for (i, g) in grants.iter().enumerate() {
            write_grant(list.reborrow().get(len(i)), g);
        }
        Ok(())
    }

    async fn verbs(
        self: Rc<Self>,
        params: objects::VerbsParams,
        mut results: objects::VerbsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = object_id(params.get()?.get_id()?)?;
        let verbs = self
            .conn
            .shared
            .store
            .verbs_on(&self.ctx, id)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_verbs(len(verbs.len()));
        for (i, verb) in verbs.iter().enumerate() {
            list.set(len(i), verb.as_str());
        }
        Ok(())
    }

    async fn contacts(
        self: Rc<Self>,
        params: objects::ContactsParams,
        mut results: objects::ContactsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let given = params.get()?.get_ids()?;
        if given.len() as usize > scribant_store::MAX_CONTACTS {
            return Err(Error::failed(format!(
                "at most {} contacts at once",
                scribant_store::MAX_CONTACTS
            )));
        }
        let mut ids = Vec::with_capacity(given.len() as usize);
        for id in given {
            ids.push(principal_id(id?)?);
        }
        let found = self
            .conn
            .shared
            .store
            .contacts(&self.ctx, &ids)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_contacts(len(found.len()));
        for (i, contact) in found.iter().enumerate() {
            let mut r = list.reborrow().get(len(i));
            r.set_id(contact.id.as_uuid().as_bytes());
            r.set_address(contact.address.as_str());
            r.set_name(contact.name.as_deref().unwrap_or(""));
        }
        Ok(())
    }

    async fn annotations(
        self: Rc<Self>,
        params: objects::AnnotationsParams,
        mut results: objects::AnnotationsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = object_id(params.get()?.get_id()?)?;
        let found = self
            .conn
            .shared
            .store
            .annotations(&self.ctx, id)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_annotations(len(found.len()));
        for (i, a) in found.iter().enumerate() {
            convert::write_annotation(list.reborrow().get(len(i)), a);
        }
        Ok(())
    }

    async fn open_doc(
        self: Rc<Self>,
        params: objects::OpenDocParams,
        results: objects::OpenDocResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        super::documents::open(&self.conn, self.ctx.clone(), params, results).await
    }
}

/// A grant, as the protocol sends it.
fn write_grant(mut r: scribant_proto::scribant_capnp::grant_record::Builder<'_>, g: &Grant) {
    r.set_id(g.id.as_uuid().as_bytes());
    r.set_object(g.object.as_uuid().as_bytes());
    r.set_principal(g.principal.as_uuid().as_bytes());
    r.set_role(g.role.as_str());
    r.set_granted_by(g.granted_by.as_uuid().as_bytes());
    r.set_granted_at(micros(g.granted_at));
    r.set_expires_at(g.expires_at.map_or(0, micros));
    r.set_reason(g.reason.as_deref().unwrap_or(""));
    r.set_field(g.field.as_ref().map_or("", |f| f.as_str()));
    if let Some(via) = g.via {
        r.set_via(via.as_uuid().as_bytes());
    }
}
