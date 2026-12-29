//! App actions over RPC (spec 7.3, decision 0053): one method for every app the server runs,
//! each action run at most once for the id the client chose.

use std::rc::Rc;

use capnp::Error;
use scribant_model::{MutationId, Namespace};
use scribant_proto::convert::{self as proto, BODY_INLINE_BYTES, len};
use scribant_proto::scribant_capnp::{action_result, apps};
use scribant_sdk::{Action, Error as AppError, Outcome};
use scribant_store::PermissionContext;

use super::Conn;
use super::convert::{bad, object_id, refused};

/// The longest action input, in bytes: a message body at its cap of 40,000 characters, in
/// JSON, with room to spare (spec 5.13).
const MAX_INPUT_BYTES: usize = 256 * 1024;

pub(crate) struct AppsImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
}

impl AppsImpl {
    pub(crate) const fn new(conn: Rc<Conn>, ctx: PermissionContext) -> Self {
        Self { conn, ctx }
    }
}

fn write_result(mut b: action_result::Builder<'_>, result: &Result<Outcome, AppError>, seq: u64) {
    match result {
        Ok(outcome) => {
            let mut o = b.init_done();
            o.set_seq(seq);
            o.set_message(outcome.message.as_deref().unwrap_or_default());
            if let Some(open) = outcome.open {
                o.set_open(open.as_uuid().as_bytes());
            }
            o.set_refresh(outcome.refresh);
            if let Some(data) = &outcome.data {
                o.set_data(data.to_string().as_str());
            }
        }
        Err(AppError::NotFound) => b.set_not_found(()),
        Err(AppError::Denied { action }) => b.set_denied(action.as_str()),
        Err(AppError::OutOfScope(what)) => b.set_out_of_scope(what.as_str()),
        Err(AppError::Invalid(errors)) => {
            let mut list = b.init_invalid(len(errors.len()));
            for (i, e) in errors.iter().enumerate() {
                list.set(len(i), e.as_str());
            }
        }
        Err(AppError::Conflict { current }) => {
            let c = b.init_conflict();
            if let Some(current) = current {
                proto::write_object(c, current, BODY_INLINE_BYTES);
            }
        }
        Err(AppError::Refused(why)) => b.set_refused(why.as_str()),
        Err(AppError::Failed) => b.set_failed(()),
    }
}

impl apps::Server for AppsImpl {
    async fn act(
        self: Rc<Self>,
        params: apps::ActParams,
        mut results: apps::ActResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let id = proto::uuid(params.get_id()?)
            .map(MutationId::from_uuid)
            .map_err(bad)?;
        let app: Namespace = params
            .get_app()?
            .to_str()?
            .parse()
            .map_err(|_| Error::failed("malformed request: not an app id".into()))?;
        let target = match params.get_target()? {
            [] => None,
            data => Some(object_id(data)?),
        };
        let input = params.get_input()?.to_str()?;
        if input.len() > MAX_INPUT_BYTES {
            return Err(Error::failed(format!(
                "malformed request: an action's input is at most {MAX_INPUT_BYTES} bytes"
            )));
        }
        let input = if input.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_str(input)
                .map_err(|_| Error::failed("malformed request: input is not JSON".into()))?
        };
        let action = Action {
            name: params.get_name()?.to_str()?.to_owned(),
            target,
            input,
        };
        let result = self
            .conn
            .shared
            .apps
            .act_once(&self.ctx, id, &app, &action)
            .await;
        // Read after the action, so it covers everything the action wrote, and for a result
        // kept from before, everything that run wrote too.
        let seq = if result.is_ok() {
            self.conn
                .shared
                .store
                .head(&self.ctx)
                .await
                .map_err(refused)?
        } else {
            0
        };
        write_result(results.get().init_result(), &result, seq);
        Ok(())
    }
}
