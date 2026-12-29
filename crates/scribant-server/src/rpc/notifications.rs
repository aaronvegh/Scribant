//! Notifications over RPC (spec 8.6, 5.10, decision 0033). A device woken by a content-free
//! push fetches what it was woken for; a connected client has it already, through sync.

use std::rc::Rc;

use capnp::Error;
use scribant_model::AnnotationId;
use scribant_proto::convert::{self as proto, BODY_CHUNK_BYTES};
use scribant_proto::scribant_capnp::notifications;
use scribant_store::PermissionContext;

use super::Conn;
use super::convert::{bad, refused};

pub(crate) struct NotificationsImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
}

impl NotificationsImpl {
    pub(crate) const fn new(conn: Rc<Conn>, ctx: PermissionContext) -> Self {
        Self { conn, ctx }
    }
}

impl notifications::Server for NotificationsImpl {
    async fn fetch(
        self: Rc<Self>,
        params: notifications::FetchParams,
        mut results: notifications::FetchResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = proto::uuid(params.get()?.get_id()?)
            .map(AnnotationId::from_uuid)
            .map_err(bad)?;
        let found = self
            .conn
            .shared
            .store
            .notification(&self.ctx, id)
            .await
            .map_err(refused)?;
        let mut out = results.get();
        proto::write_annotation(out.reborrow().init_notification(), &found.annotation);
        proto::write_object(
            out.reborrow().init_object(),
            &found.object,
            BODY_CHUNK_BYTES,
        );
        out.set_actor_name(found.actor_name.as_deref().unwrap_or_default());
        out.set_unread(found.unread);
        Ok(())
    }
}
