//! Devices and admin tasks over RPC (spec 2.3, 10.1, 10.3, decision 0011). The store checks who
//! may do what; these interfaces only translate.

use std::rc::Rc;

use capnp::Error;
use scribant_authz::OrgRole;
use scribant_model::ObjectId;
use scribant_model::{DeviceId, PrincipalId};
use scribant_proto::convert::{self, len, micros};
use scribant_proto::scribant_capnp::{
    address_target, admin, backup_run, device_info, devices, emergency_request, mail_address,
    mail_domain,
};
use scribant_store::{
    AddressTarget, AuditQuery, BackupBucket, BackupPlace, BackupRun, BackupSchedule, Device,
    EmergencyRequest, JobId, MailAddress, MailDomain, NewBackupSettings, NewDkimKey, NewMailDomain,
    PermissionContext, PushEnvironment,
};

use super::Conn;
use super::convert::{bad, refused};
use crate::domains::{self, DKIM_PURPOSE, Domain, Found};
use crate::secrets::new_code;

fn no_randomness(error: &crate::secrets::SecretsError) -> Error {
    tracing::error!(%error, "no randomness for an enrolment code");
    Error::failed("internal error".into())
}

fn principal(data: &[u8]) -> Result<PrincipalId, Error> {
    Ok(PrincipalId::from_uuid(convert::uuid(data).map_err(bad)?))
}

fn org_role(reader: capnp::text::Reader<'_>) -> Result<OrgRole, Error> {
    let role = convert::text(reader).map_err(bad)?;
    OrgRole::parse(&role).ok_or_else(|| Error::failed(format!("no org role {role:?}")))
}

fn write_device(mut b: device_info::Builder<'_>, d: &Device) {
    b.set_id(d.id.as_uuid().as_bytes());
    b.set_user(d.user.as_uuid().as_bytes());
    b.set_name(d.name.as_str());
    b.set_platform(d.platform.as_str());
    b.set_key_kind(d.key_kind.as_str());
    b.set_state(match d.state {
        scribant_store::DeviceState::Pending => "pending",
        scribant_store::DeviceState::Active => "active",
        scribant_store::DeviceState::Revoked => "revoked",
    });
    b.set_added_at(micros(d.added_at));
    b.set_last_seen_at(d.last_seen_at.map_or(0, micros));
    b.set_revoked_at(d.revoked_at.map_or(0, micros));
}

/// A failure of the server itself, logged and reported without detail.
fn internal(what: &str, error: &impl std::fmt::Display) -> Error {
    tracing::error!(%error, "{what}");
    Error::failed("internal error".into())
}

/// What a domain's last check found, as the server recorded it.
#[derive(serde::Serialize, serde::Deserialize)]
struct LastCheck {
    records: Vec<Found>,
}

fn write_upgrade(
    mut b: scribant_proto::scribant_capnp::upgrade_run::Builder<'_>,
    upgrade: &scribant_store::Upgrade,
) {
    if let Some(who) = upgrade.asked_by {
        b.set_asked_by(who.as_uuid().as_bytes());
    }
    b.set_asked_at(micros(upgrade.asked_at));
    b.set_from(upgrade.from.as_str());
    b.set_version(upgrade.version.as_str());
    let Some(progress) = &upgrade.progress else {
        return;
    };
    b.set_started_at(micros(progress.started_at));
    b.set_step(progress.step.as_str());
    b.set_backup_at(progress.backup_at.map_or(0, micros));
    b.set_away_from(progress.away_from.map_or(0, micros));
    b.set_finished_at(progress.finished_at.map_or(0, micros));
    b.set_outcome(
        progress
            .outcome
            .map_or("", scribant_store::UpgradeOutcome::as_str),
    );
    b.set_error(progress.error.as_deref().unwrap_or_default());
}

/// Writes `domain`, with the records it needs and what its last check found of each.
fn write_domain(mut b: mail_domain::Builder<'_>, conn: &Conn, host: &str, domain: &MailDomain) {
    b.set_id(domain.id.as_bytes());
    b.set_name(domain.name.as_str());
    b.set_created_at(micros(domain.created_at));
    b.set_checked_at(domain.checked_at.map_or(0, micros));
    b.set_verified_at(domain.verified_at.map_or(0, micros));
    let checked: Vec<Found> = domain
        .last_check
        .clone()
        .map(serde_json::from_value::<LastCheck>)
        .transpose()
        .unwrap_or_else(|error| {
            tracing::warn!(%error, domain = %domain.name, "an unreadable last check");
            None
        })
        .map(|c| c.records)
        .unwrap_or_default();
    let wanted = conn.shared.mail.wanted(&Domain {
        host,
        hosts: &[],
        name: &domain.name,
        selector: &domain.dkim_selector,
        public_key: &domain.dkim_public_key,
    });
    let mut list = b.init_records(len(wanted.len()));
    for (i, w) in wanted.iter().enumerate() {
        let mut r = list.reborrow().get(len(i));
        r.set_kind(w.kind.as_str());
        r.set_name(w.name.as_str());
        r.set_record_type(w.record_type);
        r.set_value(w.value.as_str());
        match checked.iter().find(|f| f.kind == w.kind) {
            Some(found) => {
                r.set_status(found.status.as_str());
                r.set_note(found.note.as_str());
                let mut f = r.init_found(len(found.records.len()));
                for (j, text) in found.records.iter().enumerate() {
                    f.set(len(j), text.as_str());
                }
            }
            None => r.set_status("unchecked"),
        }
    }
}

fn write_address(mut b: mail_address::Builder<'_>, a: &MailAddress) {
    b.set_address(a.address.as_str());
    b.set_mailbox(a.mailbox.as_uuid().as_bytes());
    if let Some(user) = a.user {
        b.set_user(user.as_uuid().as_bytes());
    }
    b.set_role_address(a.role_address.as_deref().unwrap_or_default());
    b.set_created_at(micros(a.created_at));
    b.set_verified(a.verified);
    b.set_sends(a.sends);
}

fn address_target(r: address_target::Reader<'_>) -> Result<AddressTarget, Error> {
    Ok(match r.which().map_err(|e| bad(e.into()))? {
        address_target::Which::User(user) => AddressTarget::User(principal(user?)?),
        address_target::Which::Mailbox(mailbox) => {
            AddressTarget::Mailbox(ObjectId::from_uuid(convert::uuid(mailbox?).map_err(bad)?))
        }
    })
}

pub(crate) struct DevicesImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
    /// The device signed in, which offers codes for its user's next.
    device: DeviceId,
}

impl DevicesImpl {
    pub(crate) const fn new(conn: Rc<Conn>, ctx: PermissionContext, device: DeviceId) -> Self {
        Self { conn, ctx, device }
    }
}

impl devices::Server for DevicesImpl {
    async fn list(
        self: Rc<Self>,
        params: devices::ListParams,
        mut results: devices::ListResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let user = convert::optional_uuid(params.get()?.get_user()?)
            .map_err(bad)?
            .map_or(self.ctx.actor(), PrincipalId::from_uuid);
        let found = self
            .conn
            .shared
            .store
            .devices(&self.ctx, user)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_devices(len(found.len()));
        for (i, d) in found.iter().enumerate() {
            write_device(list.reborrow().get(len(i)), d);
        }
        Ok(())
    }

    async fn revoke(
        self: Rc<Self>,
        params: devices::RevokeParams,
        _results: devices::RevokeResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let device = DeviceId::from_uuid(convert::uuid(params.get()?.get_device()?).map_err(bad)?);
        self.conn
            .shared
            .store
            .revoke_device(&self.ctx, device)
            .await
            .map_err(refused)
    }

    async fn offer(
        self: Rc<Self>,
        _params: devices::OfferParams,
        mut results: devices::OfferResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let code = new_code().map_err(|e| no_randomness(&e))?;
        let issued = self
            .conn
            .shared
            .store
            .offer_device_code(&self.ctx, self.device, &code.hash())
            .await
            .map_err(refused)?;
        let mut r = results.get();
        r.set_code(code.to_string().as_str());
        r.set_expires_at(micros(issued.expires_at));
        Ok(())
    }

    async fn register_push(
        self: Rc<Self>,
        params: devices::RegisterPushParams,
        _results: devices::RegisterPushResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let token = convert::text(params.get_token()?).map_err(bad)?;
        let environment = convert::text(params.get_environment()?).map_err(bad)?;
        let token = if token.is_empty() {
            None
        } else {
            let environment = PushEnvironment::parse(&environment).map_err(refused)?;
            Some((token.as_str(), environment))
        };
        self.conn
            .shared
            .store
            .register_push(&self.ctx, self.device, token)
            .await
            .map_err(refused)
    }
}

pub(crate) struct AdminImpl {
    conn: Rc<Conn>,
    ctx: PermissionContext,
}

impl AdminImpl {
    pub(crate) const fn new(conn: Rc<Conn>, ctx: PermissionContext) -> Self {
        Self { conn, ctx }
    }
}

impl admin::Server for AdminImpl {
    async fn invite(
        self: Rc<Self>,
        params: admin::InviteParams,
        mut results: admin::InviteResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let name = convert::text(params.get()?.get_name()?).map_err(bad)?;
        let code = new_code().map_err(|e| no_randomness(&e))?;
        let issued = self
            .conn
            .shared
            .store
            .invite(&self.ctx, &name, &code.hash())
            .await
            .map_err(refused)?;
        let mut r = results.get();
        r.set_user(issued.user.as_uuid().as_bytes());
        r.set_code(code.to_string().as_str());
        r.set_expires_at(micros(issued.expires_at));
        Ok(())
    }

    async fn issue_code(
        self: Rc<Self>,
        params: admin::IssueCodeParams,
        mut results: admin::IssueCodeResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let user = PrincipalId::from_uuid(convert::uuid(params.get()?.get_user()?).map_err(bad)?);
        let code = new_code().map_err(|e| no_randomness(&e))?;
        let issued = self
            .conn
            .shared
            .store
            .issue_enrolment_code(&self.ctx, user, &code.hash())
            .await
            .map_err(refused)?;
        let mut r = results.get();
        r.set_code(code.to_string().as_str());
        r.set_expires_at(micros(issued.expires_at));
        Ok(())
    }
    async fn org_roles(
        self: Rc<Self>,
        _params: admin::OrgRolesParams,
        mut results: admin::OrgRolesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let holders = self
            .conn
            .shared
            .store
            .org_roles(&self.ctx)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_holders(len(holders.len()));
        for (i, (user, role)) in holders.iter().enumerate() {
            let mut b = list.reborrow().get(len(i));
            b.set_user(user.as_uuid().as_bytes());
            b.set_role(role.as_str());
        }
        Ok(())
    }

    async fn people(
        self: Rc<Self>,
        _params: admin::PeopleParams,
        mut results: admin::PeopleResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let people = self
            .conn
            .shared
            .store
            .console_people(&self.ctx)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_people(len(people.len()));
        for (i, person) in people.iter().enumerate() {
            let mut b = list.reborrow().get(len(i));
            b.set_id(person.id.as_uuid().as_bytes());
            b.set_name(person.name.as_str());
            b.set_active(person.active);
            b.set_added_at(micros(person.added_at));
            let mut roles = b.reborrow().init_roles(len(person.roles.len()));
            for (j, role) in person.roles.iter().enumerate() {
                roles.set(len(j), role.as_str());
            }
            let mut groups = b.reborrow().init_groups(len(person.groups.len()));
            for (j, group) in person.groups.iter().enumerate() {
                groups.set(len(j), group.as_uuid().as_bytes());
            }
            b.set_devices(person.devices);
            b.set_enrolled(person.enrolled);
            b.set_last_seen_at(person.last_seen_at.map_or(0, micros));
            b.set_code_issued_at(person.code.map_or(0, |c| micros(c.issued_at)));
            b.set_code_expires_at(person.code.map_or(0, |c| micros(c.expires_at)));
        }
        Ok(())
    }

    async fn spaces(
        self: Rc<Self>,
        _params: admin::SpacesParams,
        mut results: admin::SpacesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let spaces = self
            .conn
            .shared
            .store
            .console_spaces(&self.ctx)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_spaces(len(spaces.len()));
        for (i, space) in spaces.iter().enumerate() {
            let mut b = list.reborrow().get(len(i));
            b.set_id(space.id.as_uuid().as_bytes());
            b.set_name(space.name.as_str());
            b.set_description(space.description.as_deref().unwrap_or_default());
            b.set_open(space.open);
            b.set_home(space.home);
            b.set_created_at(micros(space.created_at));
            let mut managers = b.reborrow().init_managers(len(space.managers.len()));
            for (j, manager) in space.managers.iter().enumerate() {
                managers.set(len(j), manager.as_uuid().as_bytes());
            }
            b.set_people(space.people);
            b.set_items(space.items);
            b.set_bytes(space.bytes);
            b.set_changed_at(micros(space.changed_at));
            b.set_archived(space.archived);
        }
        Ok(())
    }

    async fn health(
        self: Rc<Self>,
        _params: admin::HealthParams,
        mut results: admin::HealthResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let shared = &self.conn.shared;
        let numbers = shared
            .store
            .health_numbers(&self.ctx)
            .await
            .map_err(refused)?;
        let progress = shared
            .search
            .progress(self.ctx.org())
            .await
            .map_err(|e| Error::failed(format!("the search index: {e}")))?;
        let mut out = results.get();
        out.set_contents(numbers.stored.contents);
        out.set_content_bytes(numbers.stored.content_bytes);
        out.set_database_bytes(numbers.stored.database_bytes);
        out.set_indexed(progress.indexed);
        out.set_index_head(progress.head);
        let mut list = out.init_jobs(len(numbers.jobs.len()));
        for (i, job) in numbers.jobs.iter().enumerate() {
            let mut b = list.reborrow().get(len(i));
            b.set_kind(job.kind.as_str());
            b.set_waiting(job.waiting);
            b.set_oldest_due_at(micros(job.oldest_due_at));
        }
        Ok(())
    }

    async fn all_devices(
        self: Rc<Self>,
        _params: admin::AllDevicesParams,
        mut results: admin::AllDevicesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let devices = self
            .conn
            .shared
            .store
            .org_devices(&self.ctx)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_devices(len(devices.len()));
        for (i, device) in devices.iter().enumerate() {
            write_device(list.reborrow().get(len(i)), device);
        }
        Ok(())
    }

    async fn withdraw_code(
        self: Rc<Self>,
        params: admin::WithdrawCodeParams,
        mut results: admin::WithdrawCodeResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let user = principal(params.get()?.get_user()?)?;
        let withdrawn = self
            .conn
            .shared
            .store
            .withdraw_enrolment_codes(&self.ctx, user)
            .await
            .map_err(refused)?;
        results.get().set_withdrawn(withdrawn);
        Ok(())
    }

    async fn set_active(
        self: Rc<Self>,
        params: admin::SetActiveParams,
        _results: admin::SetActiveResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let user = principal(params.get_user()?)?;
        self.conn
            .shared
            .store
            .set_user_active(&self.ctx, user, params.get_active())
            .await
            .map_err(refused)
    }

    async fn assign_org_role(
        self: Rc<Self>,
        params: admin::AssignOrgRoleParams,
        _results: admin::AssignOrgRoleResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let user = principal(params.get_user()?)?;
        let role = org_role(params.get_role()?)?;
        self.conn
            .shared
            .store
            .assign_org_role(&self.ctx, user, role)
            .await
            .map_err(refused)
    }

    async fn remove_org_role(
        self: Rc<Self>,
        params: admin::RemoveOrgRoleParams,
        _results: admin::RemoveOrgRoleResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let user = principal(params.get_user()?)?;
        let role = org_role(params.get_role()?)?;
        self.conn
            .shared
            .store
            .remove_org_role(&self.ctx, user, role)
            .await
            .map_err(refused)
    }

    async fn create_group(
        self: Rc<Self>,
        params: admin::CreateGroupParams,
        mut results: admin::CreateGroupResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let name = convert::text(params.get()?.get_name()?).map_err(bad)?;
        let group = self
            .conn
            .shared
            .store
            .create_group(&self.ctx, &name)
            .await
            .map_err(refused)?;
        results.get().set_group(group.as_uuid().as_bytes());
        Ok(())
    }

    async fn group_members(
        self: Rc<Self>,
        params: admin::GroupMembersParams,
        mut results: admin::GroupMembersResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let group = principal(params.get()?.get_group()?)?;
        let members = self
            .conn
            .shared
            .store
            .group_members(&self.ctx, group)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_members(len(members.len()));
        for (i, member) in members.iter().enumerate() {
            list.set(len(i), member.as_uuid().as_bytes());
        }
        Ok(())
    }

    async fn add_to_group(
        self: Rc<Self>,
        params: admin::AddToGroupParams,
        _results: admin::AddToGroupResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let group = principal(params.get_group()?)?;
        let member = principal(params.get_member()?)?;
        self.conn
            .shared
            .store
            .add_to_group(&self.ctx, group, member)
            .await
            .map_err(refused)
    }

    async fn remove_from_group(
        self: Rc<Self>,
        params: admin::RemoveFromGroupParams,
        _results: admin::RemoveFromGroupResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let group = principal(params.get_group()?)?;
        let member = principal(params.get_member()?)?;
        self.conn
            .shared
            .store
            .remove_from_group(&self.ctx, group, member)
            .await
            .map_err(refused)
    }

    async fn parked_jobs(
        self: Rc<Self>,
        _params: admin::ParkedJobsParams,
        mut results: admin::ParkedJobsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let jobs = self
            .conn
            .shared
            .store
            .parked_jobs(&self.ctx)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_jobs(len(jobs.len()));
        for (i, job) in jobs.iter().enumerate() {
            let mut b = list.reborrow().get(len(i));
            b.set_id(job.id.as_uuid().as_bytes());
            b.set_kind(job.kind.as_str());
            b.set_attempts(job.attempts);
            b.set_last_error(job.last_error.as_deref().unwrap_or_default());
            b.set_created_at(micros(job.created_at));
        }
        Ok(())
    }

    async fn retry_job(
        self: Rc<Self>,
        params: admin::RetryJobParams,
        _results: admin::RetryJobResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = JobId::from_uuid(convert::uuid(params.get()?.get_id()?).map_err(bad)?);
        self.conn
            .shared
            .store
            .retry_job(&self.ctx, id)
            .await
            .map_err(refused)
    }

    async fn add_mail_domain(
        self: Rc<Self>,
        params: admin::AddMailDomainParams,
        mut results: admin::AddMailDomainResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let shared = &self.conn.shared;
        let name = convert::text(params.get()?.get_name()?).map_err(bad)?;
        let name = scribant_store::check_mail_domain(&name).map_err(refused)?;
        // Who may, before the work of making a key.
        shared
            .store
            .may_manage_mail(&self.ctx)
            .await
            .map_err(refused)?;
        let host = shared
            .store
            .host_of_org(self.ctx.org())
            .await
            .map_err(refused)?;
        let pair = tokio::task::spawn_blocking(domains::make_dkim_key)
            .await
            .map_err(|e| internal("making a DKIM key stopped", &e))?
            .map_err(|e| internal("making a DKIM key failed", &e))?;
        let id = uuid::Uuid::now_v7();
        let (key_version, sealed) = shared
            .files
            .seal_secret(self.ctx.org(), DKIM_PURPOSE, id, &pair.private)
            .await
            .map_err(|e| internal("sealing a DKIM key failed", &e))?;
        let new = NewMailDomain {
            id,
            name,
            dkim: NewDkimKey {
                selector: domains::selector(shared.store.now()),
                public_key: pair.public,
                sealed,
                key_version,
            },
        };
        let domain = shared
            .store
            .add_mail_domain(&self.ctx, &new)
            .await
            .map_err(refused)?;
        write_domain(results.get().init_domain(), &self.conn, &host, &domain);
        Ok(())
    }

    async fn mail_domains(
        self: Rc<Self>,
        _params: admin::MailDomainsParams,
        mut results: admin::MailDomainsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let store = &self.conn.shared.store;
        let found = store.mail_domains(&self.ctx).await.map_err(refused)?;
        let host = store.host_of_org(self.ctx.org()).await.map_err(refused)?;
        let mut list = results.get().init_domains(len(found.len()));
        for (i, domain) in found.iter().enumerate() {
            write_domain(list.reborrow().get(len(i)), &self.conn, &host, domain);
        }
        Ok(())
    }

    async fn check_mail_domain(
        self: Rc<Self>,
        params: admin::CheckMailDomainParams,
        mut results: admin::CheckMailDomainResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let shared = &self.conn.shared;
        let name = convert::text(params.get()?.get_name()?).map_err(bad)?;
        let domain = shared
            .store
            .mail_domain(&self.ctx, &name)
            .await
            .map_err(refused)?;
        let host = shared
            .store
            .host_of_org(self.ctx.org())
            .await
            .map_err(refused)?;
        let hosts: Vec<String> = shared
            .store
            .org_hosts(self.ctx.org())
            .await
            .map_err(refused)?
            .into_iter()
            .map(|h| h.host)
            .collect();
        let found = shared
            .mail
            .check(&Domain {
                host: &host,
                hosts: &hosts,
                name: &domain.name,
                selector: &domain.dkim_selector,
                public_key: &domain.dkim_public_key,
            })
            .await
            .map_err(|e| internal("checking a mail domain failed", &e))?;
        let verified = domains::verified(&found);
        tracing::info!(domain = %domain.name, verified, "mail domain checked");
        let last = serde_json::to_value(LastCheck { records: found })
            .map_err(|e| internal("recording a check failed", &e))?;
        let domain = shared
            .store
            .record_mail_domain_check(&self.ctx, &domain.name, &last, verified)
            .await
            .map_err(refused)?;
        write_domain(results.get().init_domain(), &self.conn, &host, &domain);
        Ok(())
    }

    async fn remove_mail_domain(
        self: Rc<Self>,
        params: admin::RemoveMailDomainParams,
        _results: admin::RemoveMailDomainResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let name = convert::text(params.get()?.get_name()?).map_err(bad)?;
        self.conn
            .shared
            .store
            .remove_mail_domain(&self.ctx, &name)
            .await
            .map_err(refused)
    }

    async fn add_mail_address(
        self: Rc<Self>,
        params: admin::AddMailAddressParams,
        mut results: admin::AddMailAddressResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let address = convert::text(params.get_address()?).map_err(bad)?;
        let target = address_target(params.get_target()?)?;
        let added = self
            .conn
            .shared
            .store
            .add_mail_address(&self.ctx, &address, target)
            .await
            .map_err(refused)?;
        write_address(results.get().init_added(), &added);
        Ok(())
    }

    async fn mail_addresses(
        self: Rc<Self>,
        _params: admin::MailAddressesParams,
        mut results: admin::MailAddressesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let found = self
            .conn
            .shared
            .store
            .mail_addresses(&self.ctx)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_addresses(len(found.len()));
        for (i, a) in found.iter().enumerate() {
            write_address(list.reborrow().get(len(i)), a);
        }
        Ok(())
    }

    async fn server_version(
        self: Rc<Self>,
        _params: admin::ServerVersionParams,
        mut results: admin::ServerVersionResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let shared = &self.conn.shared;
        shared
            .store
            .may_see_health(&self.ctx)
            .await
            .map_err(refused)?;
        let known = shared.releases.known();
        let mut out = results.get();
        out.set_version(crate::releases::Version::current().to_string());
        out.set_read_at(known.read_at.map_or(0, micros));
        out.set_has_waiting(known.waiting.is_some());
        if let Some(release) = &known.waiting {
            let mut b = out.reborrow().init_waiting();
            b.set_version(release.version.to_string());
            b.set_published(release.published.as_str());
            b.set_summary(release.summary.as_str());
            b.set_notes(release.notes.as_deref().unwrap_or_default());
            b.set_apps(release.apps.map(|v| v.to_string()).unwrap_or_default());
            let mut changes = b.init_changes(len(release.changes.len()));
            for (i, change) in release.changes.iter().enumerate() {
                changes.set(len(i), change.as_str());
            }
        }
        let status = shared
            .store
            .upgrade_status(&self.ctx)
            .await
            .map_err(refused)?;
        out.set_can_upgrade(status.helper);
        out.set_has_upgrade(status.last.is_some());
        if let Some(upgrade) = &status.last {
            write_upgrade(out.init_upgrade(), upgrade);
        }
        Ok(())
    }

    async fn rename_org(
        self: Rc<Self>,
        params: admin::RenameOrgParams,
        _results: admin::RenameOrgResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let name = convert::text(params.get()?.get_name()?).map_err(bad)?;
        self.conn
            .shared
            .store
            .rename_org(&self.ctx, &name)
            .await
            .map_err(refused)
    }

    async fn upgrade_server(
        self: Rc<Self>,
        params: admin::UpgradeServerParams,
        _results: admin::UpgradeServerResults,
    ) -> Result<(), Error> {
        use crate::releases::Version;
        let _call = self.conn.begin_call()?;
        let shared = &self.conn.shared;
        let asked = convert::text(params.get()?.get_version()?).map_err(bad)?;
        let version: Version = asked
            .parse()
            .map_err(|_| Error::failed("that is not a version".into()))?;
        // The helper judges for itself what may be installed. This only tells someone sooner
        // that what they ask for is not there.
        let known = shared.releases.known();
        let there = match &known.waiting {
            Some(release) => release.version == version,
            None => known.read_at.is_none() && version > Version::current(),
        };
        if !there {
            return Err(Error::failed(format!(
                "Scribant {version} is not waiting for this server"
            )));
        }
        shared
            .store
            .ask_for_upgrade(
                &self.ctx,
                &Version::current().to_string(),
                &version.to_string(),
            )
            .await
            .map_err(refused)
    }

    async fn backups(
        self: Rc<Self>,
        _params: admin::BackupsParams,
        mut results: admin::BackupsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let shared = &self.conn.shared;
        backups_set_here(shared.backups_in_console)?;
        let status = shared
            .store
            .backup_status(&self.ctx)
            .await
            .map_err(refused)?;
        let mut out = results.get().init_status();
        let mut settings = out.reborrow().init_settings();
        settings.set_every_hours(status.schedule.every_hours);
        settings.set_at_hour(status.schedule.at_hour);
        settings.set_time_zone(status.schedule.time_zone.as_str());
        settings.set_keep_days(status.schedule.keep_days);
        settings.set_place(status.place.kind());
        if let BackupPlace::S3(bucket) = &status.place {
            settings.set_bucket(bucket.bucket.as_str());
            settings.set_region(bucket.region.as_str());
            settings.set_endpoint(bucket.endpoint.as_deref().unwrap_or_default());
            settings.set_access_key_id(bucket.access_key_id.as_str());
        }
        out.set_now(micros(status.now));
        out.set_asked_at(status.asked_at.map_or(0, micros));
        out.set_service_seen_at(status.service_seen_at.map_or(0, micros));
        out.set_running_since(status.running_since.map_or(0, micros));
        out.set_has_kept(status.kept.is_some());
        if let Some(kept) = status.kept {
            out.set_kept_count(kept.count);
            out.set_kept_bytes(kept.bytes);
            out.set_kept_at(micros(kept.at));
        }
        out.set_place_error(status.place_error.as_deref().unwrap_or_default());
        out.set_has_last_good(status.last_good.is_some());
        if let Some(run) = &status.last_good {
            write_backup_run(out.reborrow().init_last_good(), run);
        }
        out.set_has_last(status.last.is_some());
        if let Some(run) = &status.last {
            write_backup_run(out.init_last(), run);
        }
        Ok(())
    }

    async fn set_backups(
        self: Rc<Self>,
        params: admin::SetBackupsParams,
        _results: admin::SetBackupsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let shared = &self.conn.shared;
        backups_set_here(shared.backups_in_console)?;
        let params = params.get()?;
        let settings = params.get_settings()?;
        let text = |field: capnp::Result<capnp::text::Reader<'_>>| -> Result<String, Error> {
            convert::text(field?).map_err(bad)
        };
        let place = match text(settings.get_place())?.as_str() {
            "folder" => BackupPlace::Folder,
            "s3" => BackupPlace::S3(BackupBucket {
                bucket: text(settings.get_bucket())?,
                region: text(settings.get_region())?,
                endpoint: Some(text(settings.get_endpoint())?).filter(|e| !e.is_empty()),
                access_key_id: text(settings.get_access_key_id())?,
            }),
            other => {
                return Err(Error::failed(format!(
                    "backups go to \"folder\" or \"s3\", not {other:?}"
                )));
            }
        };
        // The secret is sealed before it reaches the store, and is not logged or audited.
        let secret = zeroize::Zeroizing::new(text(params.get_secret())?);
        let sealed_secret = if secret.is_empty() || place == BackupPlace::Folder {
            None
        } else {
            if secret.len() > 512 || !secret.chars().all(|c| c.is_ascii_graphic()) {
                return Err(Error::failed(
                    "the bucket's secret access key is not one".into(),
                ));
            }
            Some(
                shared
                    .keys
                    .master()
                    .seal_place_secret(&secret)
                    .map_err(|error| {
                        tracing::error!(%error, "sealing a bucket's secret");
                        Error::failed("internal error".into())
                    })?,
            )
        };
        let new = NewBackupSettings {
            schedule: BackupSchedule {
                every_hours: settings.get_every_hours(),
                at_hour: settings.get_at_hour(),
                time_zone: text(settings.get_time_zone())?,
                keep_days: settings.get_keep_days(),
            },
            place,
            sealed_secret,
        };
        shared
            .store
            .set_backups(&self.ctx, &new)
            .await
            .map_err(refused)
    }

    async fn back_up_now(
        self: Rc<Self>,
        _params: admin::BackUpNowParams,
        _results: admin::BackUpNowResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let shared = &self.conn.shared;
        backups_set_here(shared.backups_in_console)?;
        shared
            .store
            .ask_for_backup(&self.ctx)
            .await
            .map_err(refused)
    }

    async fn mobile_push(
        self: Rc<Self>,
        _params: admin::MobilePushParams,
        mut results: admin::MobilePushResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let on = self
            .conn
            .shared
            .store
            .mobile_push(&self.ctx)
            .await
            .map_err(refused)?;
        results.get().set_on(on);
        Ok(())
    }

    async fn appoint_manager(
        self: Rc<Self>,
        params: admin::AppointManagerParams,
        _results: admin::AppointManagerResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let space = ObjectId::from_uuid(convert::uuid(params.get_space()?).map_err(bad)?);
        let principal =
            PrincipalId::from_uuid(convert::uuid(params.get_principal()?).map_err(bad)?);
        self.conn
            .shared
            .store
            .appoint_manager(&self.ctx, space, principal)
            .await
            .map_err(refused)
    }

    async fn dismiss_manager(
        self: Rc<Self>,
        params: admin::DismissManagerParams,
        _results: admin::DismissManagerResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let space = ObjectId::from_uuid(convert::uuid(params.get_space()?).map_err(bad)?);
        let principal =
            PrincipalId::from_uuid(convert::uuid(params.get_principal()?).map_err(bad)?);
        self.conn
            .shared
            .store
            .dismiss_manager(&self.ctx, space, principal)
            .await
            .map_err(refused)
    }

    async fn archive_space(
        self: Rc<Self>,
        params: admin::ArchiveSpaceParams,
        _results: admin::ArchiveSpaceResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let space = ObjectId::from_uuid(convert::uuid(params.get_space()?).map_err(bad)?);
        self.conn
            .shared
            .store
            .archive_space(&self.ctx, space, params.get_archived())
            .await
            .map_err(refused)
    }

    async fn offboard(
        self: Rc<Self>,
        params: admin::OffboardParams,
        mut results: admin::OffboardResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let person = PrincipalId::from_uuid(convert::uuid(params.get_person()?).map_err(bad)?);
        let successor = match params.get_successor()? {
            [] => None,
            data => Some(PrincipalId::from_uuid(convert::uuid(data).map_err(bad)?)),
        };
        let done = self
            .conn
            .shared
            .store
            .offboard(&self.ctx, person, successor, params.get_hand_over())
            .await
            .map_err(refused)?;
        let mut r = results.get();
        r.set_reowned(done.reowned);
        r.set_claims_handed(done.claims_handed);
        r.set_claims_released(done.claims_released);
        Ok(())
    }

    async fn request_emergency(
        self: Rc<Self>,
        params: admin::RequestEmergencyParams,
        mut results: admin::RequestEmergencyResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let object = ObjectId::from_uuid(convert::uuid(params.get_object()?).map_err(bad)?);
        let reason = convert::text(params.get_reason()?).map_err(bad)?;
        let hours = Some(params.get_hours()).filter(|h| *h > 0);
        let asked = self
            .conn
            .shared
            .store
            .request_emergency_access(&self.ctx, object, &reason, hours)
            .await
            .map_err(refused)?;
        write_emergency(results.get().init_request(), &asked);
        Ok(())
    }

    async fn decide_emergency(
        self: Rc<Self>,
        params: admin::DecideEmergencyParams,
        mut results: admin::DecideEmergencyResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let params = params.get()?;
        let id = convert::uuid(params.get_request()?).map_err(bad)?;
        let asked = self
            .conn
            .shared
            .store
            .decide_emergency_access(&self.ctx, id, params.get_approve())
            .await
            .map_err(refused)?;
        write_emergency(results.get().init_request(), &asked);
        Ok(())
    }

    async fn end_emergency(
        self: Rc<Self>,
        params: admin::EndEmergencyParams,
        mut results: admin::EndEmergencyResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let id = convert::uuid(params.get()?.get_request()?).map_err(bad)?;
        let asked = self
            .conn
            .shared
            .store
            .end_emergency_access(&self.ctx, id)
            .await
            .map_err(refused)?;
        write_emergency(results.get().init_request(), &asked);
        Ok(())
    }

    async fn emergency_requests(
        self: Rc<Self>,
        _params: admin::EmergencyRequestsParams,
        mut results: admin::EmergencyRequestsResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let requests = self
            .conn
            .shared
            .store
            .emergency_requests(&self.ctx)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_requests(len(requests.len()));
        for (i, asked) in requests.iter().enumerate() {
            write_emergency(list.reborrow().get(len(i)), asked);
        }
        Ok(())
    }

    async fn audit_log(
        self: Rc<Self>,
        params: admin::AuditLogParams,
        mut results: admin::AuditLogResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let q = params.get()?.get_query()?;
        let id = |data: &[u8]| -> Result<Option<uuid::Uuid>, Error> {
            if data.is_empty() {
                Ok(None)
            } else {
                convert::uuid(data).map(Some).map_err(bad)
            }
        };
        let at = |micros: i64| -> Result<Option<time::OffsetDateTime>, Error> {
            if micros == 0 {
                Ok(None)
            } else {
                convert::from_micros(micros).map(Some).map_err(bad)
            }
        };
        let words = |text: capnp::text::Reader<'_>| -> Result<Option<String>, Error> {
            let text = convert::text(text).map_err(bad)?;
            Ok((!text.is_empty()).then_some(text))
        };
        let query = AuditQuery {
            before: Some(q.get_before()).filter(|b| *b > 0),
            limit: q.get_limit(),
            actor: id(q.get_actor()?)?.map(PrincipalId::from_uuid),
            action: words(q.get_action()?)?,
            object: id(q.get_object()?)?.map(ObjectId::from_uuid),
            from: at(q.get_from())?,
            to: at(q.get_to())?,
            text: words(q.get_text()?)?,
            export: q.get_export(),
        };
        let entries = self
            .conn
            .shared
            .store
            .audit_log(&self.ctx, &query)
            .await
            .map_err(refused)?;
        let mut list = results.get().init_entries(len(entries.len()));
        for (i, entry) in entries.iter().enumerate() {
            let mut b = list.reborrow().get(len(i));
            b.set_seq(entry.seq);
            b.set_at(micros(entry.at));
            if let Some(actor) = entry.actor {
                b.set_actor(actor.as_uuid().as_bytes());
            }
            b.set_action(entry.action.as_str());
            if let Some(object) = entry.object {
                b.set_object(object.as_uuid().as_bytes());
            }
            b.set_details(entry.details.to_string().as_str());
            b.set_hash(&entry.hash);
        }
        Ok(())
    }

    async fn audit_chain(
        self: Rc<Self>,
        _params: admin::AuditChainParams,
        mut results: admin::AuditChainResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let chain = self
            .conn
            .shared
            .store
            .audit_chain(&self.ctx)
            .await
            .map_err(refused)?;
        let mut r = results.get();
        r.set_rows(chain.rows);
        r.set_head(chain.head.as_deref().unwrap_or_default());
        r.set_broken_at(chain.broken_at.unwrap_or(0));
        Ok(())
    }

    async fn approve_device(
        self: Rc<Self>,
        params: admin::ApproveDeviceParams,
        _results: admin::ApproveDeviceResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let device = DeviceId::from_uuid(convert::uuid(params.get()?.get_device()?).map_err(bad)?);
        let shared = &self.conn.shared;
        shared
            .store
            .approve_device(&self.ctx, device)
            .await
            .map_err(refused)?;
        // Its person is in #home from their first device (decision 0061), which this may be.
        // Not being joined does not undo the approval: the next start joins them.
        let owner = shared
            .store
            .org_devices(&self.ctx)
            .await
            .map_err(refused)?
            .into_iter()
            .find(|d| d.id == device)
            .map(|d| d.user);
        if let Some(user) = owner
            && let Err(error) =
                crate::home::welcome(&shared.store, &shared.apps, self.ctx.org(), user).await
        {
            tracing::error!(%error, %user, "could not join a new member to #home");
        }
        Ok(())
    }

    async fn policies(
        self: Rc<Self>,
        _params: admin::PoliciesParams,
        mut results: admin::PoliciesResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let policies = self
            .conn
            .shared
            .store
            .policies(&self.ctx)
            .await
            .map_err(refused)?;
        let mut out = results.get().init_policies();
        out.set_device_approval(policies.device_approval);
        out.set_software_keys(policies.software_keys);
        out.set_max_devices(policies.max_devices.unwrap_or(0));
        out.set_space_creation(policies.space_creation.as_str());
        out.set_external_mail(policies.external_mail.as_str());
        out.set_external_previews(policies.external_previews);
        out.set_mail_receipts(policies.mail_receipts);
        out.set_emergency_approval(policies.emergency_approval);
        out.set_mobile_push(policies.mobile_push);
        out.set_trash_days(policies.trash_days);
        out.set_wipe_days(policies.wipe_days.unwrap_or(0));
        out.set_started_hidden(policies.started_hidden);
        // By name, so that the answer does not depend on a map's order.
        let mut changed: Vec<_> = policies.changed.iter().collect();
        changed.sort_by(|a, b| a.0.cmp(b.0));
        let mut list = out.init_changed(len(changed.len()));
        for (i, (policy, change)) in changed.into_iter().enumerate() {
            let mut b = list.reborrow().get(len(i));
            b.set_policy(policy.as_str());
            b.set_by(change.by.as_uuid().as_bytes());
            b.set_at(micros(change.at));
        }
        Ok(())
    }

    async fn set_policy(
        self: Rc<Self>,
        params: admin::SetPolicyParams,
        _results: admin::SetPolicyResults,
    ) -> Result<(), Error> {
        use scribant_proto::scribant_capnp::policy_value::Which;
        use scribant_store::Policy;
        let _call = self.conn.begin_call()?;
        let policy =
            match params.get()?.get_policy()?.which()? {
                Which::DeviceApproval(on) => Policy::DeviceApproval(on),
                Which::SoftwareKeys(on) => Policy::SoftwareKeys(on),
                Which::MaxDevices(most) => Policy::MaxDevices((most != 0).then_some(most)),
                Which::SpaceCreation(who) => {
                    let who = convert::text(who?).map_err(bad)?;
                    Policy::SpaceCreation(scribant_authz::SpaceCreation::parse(&who).ok_or_else(
                        || Error::failed(format!("{who:?} is not members or admins")),
                    )?)
                }
                Which::ExternalMail(who) => {
                    let who = convert::text(who?).map_err(bad)?;
                    Policy::ExternalMail(scribant_authz::ExternalMail::parse(&who).ok_or_else(
                        || Error::failed(format!("{who:?} is not members, admins or nobody")),
                    )?)
                }
                Which::ExternalPreviews(on) => Policy::ExternalPreviews(on),
                Which::MailReceipts(on) => Policy::MailReceipts(on),
                Which::EmergencyApproval(on) => Policy::EmergencyApproval(on),
                Which::MobilePush(on) => Policy::MobilePush(on),
                Which::TrashDays(days) => Policy::TrashDays(days),
                Which::WipeDays(days) => Policy::WipeDays((days != 0).then_some(days)),
                Which::StartedHidden(hidden) => Policy::StartedHidden(hidden),
            };
        self.conn
            .shared
            .store
            .set_policy(&self.ctx, policy)
            .await
            .map_err(refused)
    }

    async fn set_mobile_push(
        self: Rc<Self>,
        params: admin::SetMobilePushParams,
        _results: admin::SetMobilePushResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let on = params.get()?.get_on();
        self.conn
            .shared
            .store
            .set_mobile_push(&self.ctx, on)
            .await
            .map_err(refused)
    }

    async fn send_mail_from(
        self: Rc<Self>,
        params: admin::SendMailFromParams,
        mut results: admin::SendMailFromResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let address = convert::text(params.get()?.get_address()?).map_err(bad)?;
        let chosen = self
            .conn
            .shared
            .store
            .send_mail_from(&self.ctx, &address)
            .await
            .map_err(refused)?;
        write_address(results.get().init_chosen(), &chosen);
        Ok(())
    }

    async fn remove_mail_address(
        self: Rc<Self>,
        params: admin::RemoveMailAddressParams,
        _results: admin::RemoveMailAddressResults,
    ) -> Result<(), Error> {
        let _call = self.conn.begin_call()?;
        let address = convert::text(params.get()?.get_address()?).map_err(bad)?;
        self.conn
            .shared
            .store
            .remove_mail_address(&self.ctx, &address)
            .await
            .map_err(refused)
    }
}

/// Refuses on an instance whose backups its orgs do not set (decision 0190).
fn backups_set_here(in_console: bool) -> Result<(), Error> {
    if in_console {
        Ok(())
    } else {
        Err(Error::failed(
            "this instance's backups are not set from the console".into(),
        ))
    }
}

fn write_backup_run(mut b: backup_run::Builder<'_>, run: &BackupRun) {
    b.set_asked(run.asked);
    b.set_place(run.place.as_str());
    b.set_started_at(micros(run.started_at));
    b.set_finished_at(micros(run.finished_at));
    b.set_good(run.good);
    b.set_name(run.name.as_deref().unwrap_or_default());
    b.set_bytes(run.bytes.unwrap_or(0));
    b.set_error(run.error.as_deref().unwrap_or_default());
}

fn write_emergency(mut b: emergency_request::Builder<'_>, asked: &EmergencyRequest) {
    b.set_id(asked.id.as_bytes());
    b.set_object(asked.object.as_uuid().as_bytes());
    b.set_object_type(asked.object_type.as_str());
    b.set_space_name(asked.space_name.as_deref().unwrap_or_default());
    b.set_requester(asked.requester.as_uuid().as_bytes());
    b.set_reason(asked.reason.as_str());
    b.set_hours(asked.hours);
    b.set_state(asked.state.as_str());
    b.set_requested_at(micros(asked.requested_at));
    if let Some(by) = asked.decided_by {
        b.set_decided_by(by.as_uuid().as_bytes());
    }
    b.set_decided_at(asked.decided_at.map_or(0, micros));
    b.set_expires_at(asked.expires_at.map_or(0, micros));
}
