//! The session's root interface (spec 5.5), handed out only after sign-in.

use std::rc::Rc;

use capnp::Error;
use scribant_model::DeviceId;
use scribant_proto::convert::len;
use scribant_proto::scribant_capnp::{
    admin, apps, devices, files, notifications, objects, presence, previews, session, sync_handle,
};
use scribant_store::PermissionContext;
use uuid::Uuid;

use super::Conn;
use super::admin::{AdminImpl, DevicesImpl};
use super::apps::AppsImpl;
use super::convert::read_scope;
use super::files::FilesImpl;
use super::notifications::NotificationsImpl;
use super::objects::ObjectsImpl;
use super::previews::PreviewsImpl;
use super::{presence as presence_rpc, search, sync};

pub(crate) struct SessionImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
    /// The device signed in.
    device: DeviceId,
    /// This session's id, which binds its download tickets (decision 0031).
    session: Uuid,
}

impl SessionImpl {
    /// A session for `ctx`'s actor on `device`. Its download tickets end with the connection.
    pub(crate) fn new(conn: Rc<Conn>, ctx: PermissionContext, device: DeviceId) -> Self {
        let session = Uuid::now_v7();
        let mut closed = conn.closed();
        let shared = std::sync::Arc::clone(&conn.shared);
        let org = ctx.org();
        tokio::task::spawn_local(async move {
            let _ = closed.wait_for(|c| *c).await;
            if let Err(error) = shared.files.end_session(org, session).await {
                // They lapse within minutes regardless.
                tracing::warn!(%error, "could not end the session's download tickets");
            }
        });
        Self {
            conn,
            ctx,
            device,
            session,
        }
    }
}

impl session::Server for SessionImpl {
    async fn sync(
        self: Rc<Self>,
        params: session::SyncParams,
        mut results: session::SyncResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let cursor = params.get_cursor();
        let mut scopes = Vec::new();
        for scope in params.get_scopes()? {
            scopes.push(read_scope(scope)?);
        }
        let listener = params.get_listener()?;
        let handle = sync::start(&self.conn, self.ctx.clone(), scopes, cursor, listener).await?;
        let handle: sync_handle::Client = capnp_rpc::new_client(handle);
        results.get().set_handle(handle);
        Ok(())
    }

    async fn objects(
        self: Rc<Self>,
        _params: session::ObjectsParams,
        mut results: session::ObjectsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let objects: objects::Client =
            capnp_rpc::new_client(ObjectsImpl::new(Rc::clone(&self.conn), self.ctx.clone()));
        results.get().set_objects(objects);
        Ok(())
    }

    async fn devices(
        self: Rc<Self>,
        _params: session::DevicesParams,
        mut results: session::DevicesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let devices: devices::Client = capnp_rpc::new_client(DevicesImpl::new(
            Rc::clone(&self.conn),
            self.ctx.clone(),
            self.device,
        ));
        results.get().set_devices(devices);
        Ok(())
    }

    async fn admin(
        self: Rc<Self>,
        _params: session::AdminParams,
        mut results: session::AdminResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let admin: admin::Client =
            capnp_rpc::new_client(AdminImpl::new(Rc::clone(&self.conn), self.ctx.clone()));
        results.get().set_admin(admin);
        Ok(())
    }

    async fn files(
        self: Rc<Self>,
        _params: session::FilesParams,
        mut results: session::FilesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let files: files::Client = capnp_rpc::new_client(FilesImpl::new(
            Rc::clone(&self.conn),
            self.ctx.clone(),
            self.device,
            self.session,
        ));
        results.get().set_files(files);
        Ok(())
    }

    async fn presence(
        self: Rc<Self>,
        params: session::PresenceParams,
        mut results: session::PresenceResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let listener = params.get()?.get_listener()?;
        let presence = presence_rpc::start(&self.conn, self.ctx.clone(), listener).await?;
        let presence: presence::Client = capnp_rpc::new_client(presence);
        results.get().set_presence(presence);
        Ok(())
    }

    async fn notifications(
        self: Rc<Self>,
        _params: session::NotificationsParams,
        mut results: session::NotificationsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let notifications: notifications::Client = capnp_rpc::new_client(NotificationsImpl::new(
            Rc::clone(&self.conn),
            self.ctx.clone(),
        ));
        results.get().set_notifications(notifications);
        Ok(())
    }

    async fn search(
        self: Rc<Self>,
        params: session::SearchParams,
        mut results: session::SearchResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let request = search::read_request(params.get()?.get_request()?)?;
        let page = self
            .conn
            .shared
            .search
            .query(&self.ctx.clone(), &request)
            .await
            .map_err(search::searched)?;
        let mut out = results.get();
        out.set_next(page.next.unwrap_or(0));
        out.set_more(page.next.is_some());
        search::write_hits(out.init_hits(len(page.hits.len())), &page);
        Ok(())
    }

    async fn apps(
        self: Rc<Self>,
        _params: session::AppsParams,
        mut results: session::AppsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let apps: apps::Client =
            capnp_rpc::new_client(AppsImpl::new(Rc::clone(&self.conn), self.ctx.clone()));
        results.get().set_apps(apps);
        Ok(())
    }

    async fn previews(
        self: Rc<Self>,
        _params: session::PreviewsParams,
        mut results: session::PreviewsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let previews: previews::Client =
            capnp_rpc::new_client(PreviewsImpl::new(Rc::clone(&self.conn), self.ctx.clone()));
        results.get().set_previews(previews);
        Ok(())
    }
}
