//! Moving store values in and out of protocol messages. Readers here parse network input.

use capnp::Error;
use scribant_model::{GrantId, MutationId, ObjectId, PrincipalId};
use scribant_proto::convert::{self, BODY_INLINE_BYTES, ProtoError, len};
use scribant_proto::scribant_capnp::{directory, mutation, mutation_result, scope};
use scribant_store::{
    Directory, Mutation, MutationResult, NewObject, Operation, Scope, StoreError,
};
use serde_json::Value;

/// A protocol error, as the caller sees it.
#[allow(clippy::needless_pass_by_value, reason = "used with `map_err`")]
pub(crate) fn bad(error: ProtoError) -> Error {
    Error::failed(format!("malformed request: {error}"))
}

/// A store error, as the caller sees it. Failures of the server itself are logged and reported
/// without detail.
pub(crate) fn refused(error: StoreError) -> Error {
    match error {
        StoreError::Database(_)
        | StoreError::Migration(_)
        | StoreError::UnsafeRole(_)
        | StoreError::AuditNotInstalled(_)
        | StoreError::AuditExposed(_)
        | StoreError::NoSigningKey
        | StoreError::Corrupt(_) => {
            tracing::error!(%error, "store failure");
            Error::failed("internal error".into())
        }
        StoreError::UnknownActor(_) | StoreError::OrgNotFound => {
            Error::disconnected("the session has ended".into())
        }
        other => Error::failed(other.to_string()),
    }
}

pub(crate) fn object_id(data: &[u8]) -> Result<ObjectId, Error> {
    convert::uuid(data).map(ObjectId::from_uuid).map_err(bad)
}

pub(crate) fn principal_id(data: &[u8]) -> Result<PrincipalId, Error> {
    convert::uuid(data).map(PrincipalId::from_uuid).map_err(bad)
}

pub(crate) fn read_scope(r: scope::Reader<'_>) -> Result<Scope, Error> {
    Ok(match r.which().map_err(|e| bad(e.into()))? {
        scope::Which::Container(id) => Scope::Container(object_id(id?)?),
        scope::Which::Object(id) => Scope::Object(object_id(id?)?),
        scope::Which::Own(()) => Scope::Own,
    })
}

pub(crate) fn write_scope(mut b: scope::Builder<'_>, s: Scope) {
    match s {
        Scope::Container(id) => b.set_container(id.as_uuid().as_bytes()),
        Scope::Object(id) => b.set_object(id.as_uuid().as_bytes()),
        Scope::Own => b.set_own(()),
    }
}

/// Writes the directory; `ends_at` is when this server ends, if it is a demo (decision 0198).
pub(crate) fn write_directory(
    mut b: directory::Builder<'_>,
    d: &Directory,
    ends_at: Option<time::OffsetDateTime>,
) {
    b.set_org_id(d.org.as_uuid().as_bytes());
    b.set_org_name(d.org_name.as_str());
    b.set_wipe_days(d.wipe_days.unwrap_or(0));
    b.set_ends_at(ends_at.map_or(0, convert::micros));
    b.set_address(d.address.as_str());
    if let Some(home) = d.home {
        b.set_home_space(home.space.as_uuid().as_bytes());
        b.set_home_channel(home.channel.as_uuid().as_bytes());
    }
    {
        let mut people = b.reborrow().init_people(len(d.people.len()));
        for (i, p) in d.people.iter().enumerate() {
            let mut e = people.reborrow().get(len(i));
            e.set_id(p.id.as_uuid().as_bytes());
            e.set_name(p.name.as_str());
            e.set_active(p.active);
        }
    }
    {
        let mut groups = b.reborrow().init_groups(len(d.groups.len()));
        for (i, g) in d.groups.iter().enumerate() {
            let mut e = groups.reborrow().get(len(i));
            e.set_id(g.id.as_uuid().as_bytes());
            e.set_name(g.name.as_str());
            e.set_everyone(g.everyone);
            if let Some(m) = &g.mailbox {
                let mut mb = e.init_mailbox();
                mb.set_id(m.id.as_uuid().as_bytes());
                if let Some(user) = m.user {
                    mb.set_user(user.as_uuid().as_bytes());
                }
                mb.set_address(m.address.as_deref().unwrap_or_default());
                mb.set_name(m.name.as_deref().unwrap_or_default());
                if let Some(group) = m.group {
                    mb.reborrow().set_group(group.as_uuid().as_bytes());
                }
                mb.set_ticket_key(m.ticket_key.as_deref().unwrap_or_default());
                let mut delegates = mb.init_delegates(len(m.delegates.len()));
                for (j, d) in m.delegates.iter().enumerate() {
                    delegates.set(len(j), d.as_uuid().as_bytes());
                }
            }
        }
    }
    {
        let mut mine = b.reborrow().init_my_groups(len(d.my_groups.len()));
        for (i, g) in d.my_groups.iter().enumerate() {
            mine.set(len(i), g.as_uuid().as_bytes());
        }
    }
    {
        let mut roles = b.reborrow().init_my_org_roles(len(d.my_org_roles.len()));
        for (i, r) in d.my_org_roles.iter().enumerate() {
            roles.set(len(i), r.as_str());
        }
    }
    let mut nav = b.init_navigation(len(d.navigation.len()));
    for (i, n) in d.navigation.iter().enumerate() {
        let mut e = nav.reborrow().get(len(i));
        e.set_id(n.id.as_uuid().as_bytes());
        if let Some(parent) = n.parent {
            e.set_parent(parent.as_uuid().as_bytes());
        }
        e.set_type(n.type_name.as_str());
        e.set_name(n.name.as_deref().unwrap_or(""));
        e.set_version(n.version);
        e.set_kind(n.kind.as_deref().unwrap_or(""));
        e.set_lifecycle(n.lifecycle.as_deref().unwrap_or(""));
    }
}

fn parse<T: std::str::FromStr>(text: &str, what: &str) -> Result<T, Error> {
    text.parse()
        .map_err(|_| Error::failed(format!("malformed request: not a {what}: {text:?}")))
}

fn json_object(r: capnp::text::Reader<'_>) -> Result<serde_json::Map<String, Value>, Error> {
    match convert::json(r).map_err(bad)? {
        Value::Object(map) => Ok(map),
        _ => Err(Error::failed(
            "malformed request: a patch must be a JSON object".into(),
        )),
    }
}

/// Reads one mutation.
pub(crate) fn read_mutation(r: mutation::Reader<'_>) -> Result<Mutation, Error> {
    let id = MutationId::from_uuid(convert::uuid(r.get_id()?).map_err(bad)?);
    let op = match r.which().map_err(|e| bad(e.into()))? {
        mutation::Which::Create(c) => {
            let c = c?;
            let mut new = NewObject::new(
                parse(&convert::text(c.get_type()?).map_err(bad)?, "type name")?,
                object_id(c.get_parent()?)?,
                convert::json(c.get_body()?).map_err(bad)?,
            );
            new.id = Some(object_id(c.get_id()?)?);
            new.owner = convert::optional_uuid(c.get_owner()?)
                .map_err(bad)?
                .map(PrincipalId::from_uuid);
            new.inherits = c.get_inherits();
            new.classification = convert::optional_text(c.get_classification()?).map_err(bad)?;
            new.retention_class = convert::optional_text(c.get_retention_class()?).map_err(bad)?;
            Operation::Create(new)
        }
        mutation::Which::Update(u) => {
            let u = u?;
            Operation::Update {
                object: object_id(u.get_object()?)?,
                base: u.get_base(),
                patch: json_object(u.get_patch()?)?,
            }
        }
        mutation::Which::Move(m) => {
            let m = m?;
            Operation::Move {
                object: object_id(m.get_object()?)?,
                base: m.get_base(),
                parent: object_id(m.get_parent()?)?,
            }
        }
        mutation::Which::Trash(b) => {
            let b = b?;
            Operation::Trash {
                object: object_id(b.get_object()?)?,
                base: b.get_base(),
            }
        }
        mutation::Which::Restore(b) => {
            let b = b?;
            Operation::Restore {
                object: object_id(b.get_object()?)?,
                base: b.get_base(),
            }
        }
        mutation::Which::Transition(t) => {
            let t = t?;
            Operation::Transition {
                object: object_id(t.get_object()?)?,
                base: t.get_base(),
                to: convert::text(t.get_to()?).map_err(bad)?,
            }
        }
        mutation::Which::Grant(g) => {
            let g = g?;
            let expires = g.get_expires_at();
            Operation::Grant {
                object: object_id(g.get_object()?)?,
                principal: principal_id(g.get_principal()?)?,
                role: parse(&convert::text(g.get_role()?).map_err(bad)?, "role name")?,
                expires_at: if expires == 0 {
                    None
                } else {
                    Some(convert::from_micros(expires).map_err(bad)?)
                },
                reason: convert::optional_text(g.get_reason()?).map_err(bad)?,
            }
        }
        mutation::Which::Revoke(grant) => Operation::Revoke {
            grant: GrantId::from_uuid(convert::uuid(grant?).map_err(bad)?),
        },
        mutation::Which::SetInherits(s) => {
            let s = s?;
            Operation::SetInherits {
                object: object_id(s.get_object()?)?,
                base: s.get_base(),
                inherits: s.get_inherits(),
                capped: s.get_capped(),
                copy_inherited: s.get_copy_inherited(),
            }
        }
        mutation::Which::TransferOwner(t) => {
            let t = t?;
            Operation::TransferOwner {
                object: object_id(t.get_object()?)?,
                base: t.get_base(),
                owner: principal_id(t.get_owner()?)?,
            }
        }
        mutation::Which::Annotate(a) => read_annotate(a?)?,
        mutation::Which::ClearAnnotation(c) => read_clear_annotation(c?)?,
    };
    Ok(Mutation { id, op })
}

fn read_annotate(a: mutation::annotate::Reader<'_>) -> Result<Operation, Error> {
    Ok(Operation::Annotate {
        object: object_id(a.get_object()?)?,
        kind: parse(
            &convert::text(a.get_kind()?).map_err(bad)?,
            "kind of annotation",
        )?,
        key: convert::text(a.get_key()?).map_err(bad)?,
        value: convert::json(a.get_value()?).map_err(bad)?,
    })
}

fn read_clear_annotation(c: mutation::clear_annotation::Reader<'_>) -> Result<Operation, Error> {
    Ok(Operation::ClearAnnotation {
        object: object_id(c.get_object()?)?,
        kind: parse(
            &convert::text(c.get_kind()?).map_err(bad)?,
            "kind of annotation",
        )?,
        key: convert::text(c.get_key()?).map_err(bad)?,
        holder: convert::optional_uuid(c.get_holder()?)
            .map_err(bad)?
            .map(PrincipalId::from_uuid),
    })
}

/// Writes one result.
pub(crate) fn write_result(mut b: mutation_result::Builder<'_>, r: &MutationResult) {
    match r {
        MutationResult::Committed {
            object,
            version,
            seq,
            grant,
            annotation,
        } => {
            let mut c = b.init_committed();
            c.set_object(object.as_uuid().as_bytes());
            c.set_version(*version);
            c.set_seq(seq.unwrap_or(0));
            if let Some(grant) = grant {
                c.set_grant(grant.as_uuid().as_bytes());
            }
            if let Some((id, version)) = annotation {
                c.set_annotation(id.as_uuid().as_bytes());
                c.set_annotation_version(*version);
            }
        }
        MutationResult::Conflict { object, current } => {
            let mut c = b.init_conflict();
            c.set_object(object.as_uuid().as_bytes());
            if let Some(current) = current {
                convert::write_object(c.init_current(), current, BODY_INLINE_BYTES);
            }
        }
        MutationResult::Denied { verb } => b.set_denied(verb.as_str()),
        MutationResult::NotFound => b.set_not_found(()),
        MutationResult::Invalid { errors } => {
            let mut list = b.init_invalid(len(errors.len()));
            for (i, e) in errors.iter().enumerate() {
                list.set(len(i), e.as_str());
            }
        }
        MutationResult::NotApplied { blocked_by } => {
            b.set_not_applied(blocked_by.as_uuid().as_bytes());
        }
    }
}
