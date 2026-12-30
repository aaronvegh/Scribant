//! Converting between the protocol's messages and the client's own types.

use scribant_model::{AnnotationId, ObjectId, OrgId};
use scribant_proto::convert;
use scribant_proto::scribant_capnp::{
    action_result, apps, directory, grant_record, mutation, mutation_result,
};

use crate::error::{ClientError, Result};
use crate::mutation::{Mutation, Op, Outcome};
use crate::outbox::rfc3339;
use crate::view::{
    DirectoryView, GrantView, GroupView, HomeView, MailboxView, NavEntryView, PersonView,
};

fn protocol(error: impl std::fmt::Display) -> ClientError {
    ClientError::Protocol(error.to_string())
}

fn id_string(data: &[u8]) -> Result<String> {
    Ok(convert::uuid(data).map_err(protocol)?.to_string())
}

fn text(reader: capnp::text::Reader<'_>) -> Result<String> {
    convert::text(reader).map_err(protocol)
}

/// The directory as the server sent it.
pub(crate) fn directory(r: directory::Reader<'_>) -> Result<DirectoryView> {
    let mut people = Vec::new();
    for p in r.get_people()? {
        people.push(PersonView {
            id: id_string(p.get_id()?)?,
            name: text(p.get_name()?)?,
            active: p.get_active(),
        });
    }
    let mut groups = Vec::new();
    let mut mailboxes = Vec::new();
    for g in r.get_groups()? {
        let id = id_string(g.get_id()?)?;
        // A mailbox's audience is an address, not a group to list (decision 0065).
        if g.has_mailbox() {
            let m = g.get_mailbox()?;
            let optional = |t: String| (!t.is_empty()).then_some(t);
            let mut delegates = Vec::new();
            for d in m.get_delegates()? {
                delegates.push(id_string(d?)?);
            }
            mailboxes.push(MailboxView {
                audience: id,
                id: id_string(m.get_id()?)?,
                user: convert::optional_uuid(m.get_user()?)
                    .map_err(protocol)?
                    .map(|u| u.to_string()),
                address: optional(text(m.get_address()?)?),
                name: optional(text(m.get_name()?)?),
                group: convert::optional_uuid(m.get_group()?)
                    .map_err(protocol)?
                    .map(|g| g.to_string()),
                delegates,
                ticket_key: optional(text(m.get_ticket_key()?)?),
            });
            continue;
        }
        groups.push(GroupView {
            id,
            name: text(g.get_name()?)?,
            everyone: g.get_everyone(),
        });
    }
    let mut my_groups = Vec::new();
    for g in r.get_my_groups()? {
        my_groups.push(id_string(g?)?);
    }
    let mut my_org_roles = Vec::new();
    for role in r.get_my_org_roles()? {
        my_org_roles.push(text(role?)?);
    }
    let mut navigation = Vec::new();
    for e in r.get_navigation()? {
        navigation.push(NavEntryView {
            id: id_string(e.get_id()?)?,
            parent: convert::optional_uuid(e.get_parent()?)
                .map_err(protocol)?
                .map(|u| u.to_string()),
            type_name: text(e.get_type()?)?,
            name: text(e.get_name()?)?,
            kind: Some(text(e.get_kind()?)?).filter(|k| !k.is_empty()),
            lifecycle: Some(text(e.get_lifecycle()?)?).filter(|l| !l.is_empty()),
            version: e.get_version(),
        });
    }
    let space = convert::optional_uuid(r.get_home_space()?).map_err(protocol)?;
    let channel = convert::optional_uuid(r.get_home_channel()?).map_err(protocol)?;
    let home = match (space, channel) {
        (Some(space), Some(channel)) => Some(HomeView {
            space: space.to_string(),
            channel: channel.to_string(),
        }),
        _ => None,
    };
    Ok(DirectoryView {
        org_id: id_string(r.get_org_id()?)?,
        org_name: text(r.get_org_name()?)?,
        people,
        groups,
        mailboxes,
        my_groups,
        my_org_roles,
        navigation,
        home,
        wipe_days: Some(r.get_wipe_days()).filter(|days| *days != 0),
        ends_at: match r.get_ends_at() {
            0 => None,
            at => Some(convert::from_micros(at).map(rfc3339).map_err(protocol)?),
        },
        address: Some(text(r.get_address()?)?).filter(|address| !address.is_empty()),
    })
}

/// A grant as the server sent it.
pub(crate) fn grant(r: grant_record::Reader<'_>) -> Result<GrantView> {
    let time = |micros: i64| convert::from_micros(micros).map(rfc3339).map_err(protocol);
    let reason = text(r.get_reason()?)?;
    let field = text(r.get_field()?)?;
    Ok(GrantView {
        id: id_string(r.get_id()?)?,
        object: id_string(r.get_object()?)?,
        principal: id_string(r.get_principal()?)?,
        role: text(r.get_role()?)?,
        granted_by: id_string(r.get_granted_by()?)?,
        granted_at: time(r.get_granted_at())?,
        expires_at: match r.get_expires_at() {
            0 => None,
            at => Some(time(at)?),
        },
        reason: (!reason.is_empty()).then_some(reason),
        field: (!field.is_empty()).then_some(field),
        via: match r.get_via()? {
            [] => None,
            via => Some(id_string(via)?),
        },
    })
}

fn set_id(id: ObjectId) -> [u8; 16] {
    *id.as_uuid().as_bytes()
}

fn write_create(mut c: mutation::create::Builder<'_>, op: &Op) {
    let Op::Create {
        object,
        type_name,
        parent,
        body,
        owner,
        inherits,
        classification,
        retention_class,
    } = op
    else {
        return;
    };
    c.set_id(&set_id(*object));
    c.set_type(type_name.as_str());
    c.set_parent(&set_id(*parent));
    c.set_body(body.to_string().as_str());
    if let Some(owner) = owner {
        c.set_owner(owner.as_uuid().as_bytes());
    }
    c.set_inherits(*inherits);
    c.set_classification(classification.as_deref().unwrap_or(""));
    c.set_retention_class(retention_class.as_deref().unwrap_or(""));
}

/// Writes a mutation into the protocol's form.
pub(crate) fn write_mutation(mut b: mutation::Builder<'_>, m: &Mutation) {
    b.set_id(m.id.as_bytes());
    match &m.op {
        Op::Create { .. } => write_create(b.init_create(), &m.op),
        Op::Update {
            object,
            base,
            patch,
        } => {
            let mut u = b.init_update();
            u.set_object(&set_id(*object));
            u.set_base(*base);
            u.set_patch(
                serde_json::Value::Object(patch.clone())
                    .to_string()
                    .as_str(),
            );
        }
        Op::Move {
            object,
            base,
            parent,
        } => {
            let mut v = b.init_move();
            v.set_object(&set_id(*object));
            v.set_base(*base);
            v.set_parent(&set_id(*parent));
        }
        Op::Trash { object, base } => {
            let mut t = b.init_trash();
            t.set_object(&set_id(*object));
            t.set_base(*base);
        }
        Op::Restore { object, base } => {
            let mut t = b.init_restore();
            t.set_object(&set_id(*object));
            t.set_base(*base);
        }
        Op::Transition { object, base, to } => {
            let mut t = b.init_transition();
            t.set_object(&set_id(*object));
            t.set_base(*base);
            t.set_to(to.as_str());
        }
        Op::Grant {
            object,
            principal,
            role,
            expires_at,
            reason,
        } => {
            let mut g = b.init_grant();
            g.set_object(&set_id(*object));
            g.set_principal(principal.as_uuid().as_bytes());
            g.set_role(role.as_str());
            g.set_expires_at(expires_at.unwrap_or(0));
            g.set_reason(reason.as_str());
        }
        Op::Revoke { grant, .. } => b.set_revoke(grant.as_bytes()),
        Op::SetInherits {
            object,
            base,
            inherits,
            capped,
            copy_inherited,
        } => {
            let mut s = b.init_set_inherits();
            s.set_object(&set_id(*object));
            s.set_base(*base);
            s.set_inherits(*inherits);
            s.set_capped(*capped);
            s.set_copy_inherited(*copy_inherited);
        }
        Op::TransferOwner {
            object,
            base,
            owner,
        } => {
            let mut t = b.init_transfer_owner();
            t.set_object(&set_id(*object));
            t.set_base(*base);
            t.set_owner(owner.as_uuid().as_bytes());
        }
        Op::Annotate { .. } | Op::ClearAnnotation { .. } => write_annotation_op(b, &m.op),
        // Sent with `Apps.act` ([`write_action`]), never in a batch of mutations.
        Op::Act { .. } => {}
    }
}

/// Writes a change to an annotation.
fn write_annotation_op(b: mutation::Builder<'_>, op: &Op) {
    match op {
        Op::Annotate {
            object,
            kind,
            key,
            value,
        } => {
            let mut a = b.init_annotate();
            a.set_object(&set_id(*object));
            a.set_kind(kind.as_str());
            a.set_key(key.as_str());
            a.set_value(value.to_string().as_str());
        }
        Op::ClearAnnotation {
            object,
            kind,
            key,
            holder,
        } => {
            let mut c = b.init_clear_annotation();
            c.set_object(&set_id(*object));
            c.set_kind(kind.as_str());
            c.set_key(key.as_str());
            if let Some(holder) = holder {
                c.set_holder(holder.as_uuid().as_bytes());
            }
        }
        _ => {}
    }
}

/// Writes an action into an `Apps.act` request; false if `m` is not an action.
pub(crate) fn write_action(mut p: apps::act_params::Builder<'_>, m: &Mutation) -> bool {
    let Op::Act {
        app,
        name,
        target,
        input,
        ..
    } = &m.op
    else {
        return false;
    };
    p.set_id(m.id.as_bytes());
    p.set_app(app.as_str());
    p.set_name(name.as_str());
    if let Some(target) = target {
        p.set_target(target.as_uuid().as_bytes());
    }
    p.set_input(input.to_string().as_str());
    true
}

/// What an app answered for an action, or `None` if the server could not complete it and it
/// stays pending, to be sent again (decision 0053).
pub(crate) fn action_outcome(org: OrgId, r: action_result::Reader<'_>) -> Result<Option<Outcome>> {
    use action_result::Which;
    Ok(Some(match r.which().map_err(protocol)? {
        Which::Done(done) => {
            let done = done?;
            let data = text(done.get_data()?)?;
            Outcome::Acted {
                seq: done.get_seq(),
                data: if data.is_empty() {
                    None
                } else {
                    Some(serde_json::from_str(&data).map_err(protocol)?)
                },
            }
        }
        Which::NotFound(()) => Outcome::NotFound,
        Which::Denied(what) => Outcome::Denied { verb: text(what?)? },
        Which::OutOfScope(what) => Outcome::Refused {
            reason: text(what?)?,
        },
        Which::Invalid(errors) => {
            let mut list = Vec::new();
            for e in errors? {
                list.push(text(e?)?);
            }
            Outcome::Invalid { errors: list }
        }
        Which::Conflict(current) => {
            let current = current?;
            let current = if current.has_id() {
                Some(Box::new(
                    convert::read_object(org, current).map_err(protocol)?,
                ))
            } else {
                None
            };
            Outcome::Conflict { current }
        }
        Which::Refused(why) => Outcome::Refused {
            reason: text(why?)?,
        },
        Which::Failed(()) => return Ok(None),
    }))
}

/// What the server answered for one mutation, or `None` for `notApplied`: another mutation in
/// the batch was refused, so this one stays pending and is sent again.
pub(crate) fn outcome(org: OrgId, r: mutation_result::Reader<'_>) -> Result<Option<Outcome>> {
    use mutation_result::Which;
    Ok(Some(match r.which().map_err(protocol)? {
        Which::Committed(c) => {
            let c = c?;
            Outcome::Committed {
                version: c.get_version(),
                seq: c.get_seq(),
                grant: convert::optional_uuid(c.get_grant()?).map_err(protocol)?,
                annotation: convert::optional_uuid(c.get_annotation()?)
                    .map_err(protocol)?
                    .map(|id| (AnnotationId::from_uuid(id), c.get_annotation_version())),
            }
        }
        Which::Conflict(c) => {
            let c = c?;
            let current = if c.has_current() {
                Some(Box::new(
                    convert::read_object(org, c.get_current()?).map_err(protocol)?,
                ))
            } else {
                None
            };
            Outcome::Conflict { current }
        }
        Which::Denied(verb) => Outcome::Denied { verb: text(verb?)? },
        Which::NotFound(()) => Outcome::NotFound,
        Which::Invalid(errors) => {
            let mut list = Vec::new();
            for e in errors? {
                list.push(text(e?)?);
            }
            Outcome::Invalid { errors: list }
        }
        Which::NotApplied(_) => return Ok(None),
    }))
}
