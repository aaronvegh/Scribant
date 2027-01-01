//! The Admin app's requests (spec 10.1): what an Owner, an Admin or an Auditor reads and does
//! to run the org. Each is one call to the server, which decides it: nothing here is kept on
//! the device, and nothing is live, so the app asks again when it shows an area.
//!
//! The answers come from the types `scribant admin` prints, whose JSON is in snake case. The app
//! reads camel case, as from every other request, so the keys are renamed on the way out; but
//! for an audit row's `details`, which is the log's own JSON and is shown as it is.

use scribant_client_core::admin::{
    AddressFor, AuditQuery, BackupPlace, BackupSettings, PolicyValue,
};
use scribant_client_core::view::{OutboxStatus, Refusal};
use scribant_client_core::{Account, Client};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::protocol::{Failure, FailureKind};

/// A request of the Admin app's, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
#[expect(
    clippy::enum_variant_names,
    reason = "each is its op's name on the wire, which begins with admin so that none is taken for another app's"
)]
enum Request {
    /// Everyone in the org, with their roles, groups, devices and any code that still works.
    AdminPeople { account: String },
    /// Invites someone by name: their id, and the invitation to give them.
    AdminInvite { account: String, name: String },
    /// A new code for someone there is, to recover their account or add a device.
    AdminIssueCode { account: String, person: String },
    /// Withdraws the code that still works for someone.
    AdminWithdrawCode { account: String, person: String },
    /// Disables someone, or enables them again.
    AdminSetActive {
        account: String,
        person: String,
        active: bool,
    },
    /// Gives or takes an org role: `owner`, `admin` or `auditor`.
    AdminSetRole {
        account: String,
        person: String,
        role: String,
        held: bool,
    },
    /// Makes a group.
    AdminCreateGroup { account: String, name: String },
    /// Puts a person or group in a group, or takes them out.
    #[serde(rename_all = "camelCase")]
    AdminSetGroupMember {
        account: String,
        group: String,
        member: String,
        member_of: bool,
    },
    /// Offboards someone who leaves (spec 10.3).
    #[serde(rename_all = "camelCase")]
    AdminOffboard {
        account: String,
        person: String,
        successor: Option<String>,
        #[serde(default)]
        hand_over: bool,
    },
    /// Every device of the org.
    AdminDevices { account: String },
    /// Approves a device that waits.
    AdminApproveDevice { account: String, device: String },
    /// Revokes a device, or turns down one that waits.
    AdminRevokeDevice { account: String, device: String },
    /// Every space of the org, by what is known of it.
    AdminSpaces { account: String },
    /// Makes a space.
    AdminCreateSpace {
        account: String,
        name: String,
        description: Option<String>,
        #[serde(default)]
        restricted: bool,
    },
    /// Makes a person or group a Manager of a space.
    AdminAppointManager {
        account: String,
        space: String,
        principal: String,
    },
    /// Takes the Manager role on a space from a person or group.
    AdminDismissManager {
        account: String,
        space: String,
        principal: String,
    },
    /// Archives a space, or brings it back.
    AdminArchiveSpace {
        account: String,
        space: String,
        archived: bool,
    },
    /// The org's policies, with who last changed each.
    AdminPolicies { account: String },
    /// Sets one policy, by its name in camel case, as `adminPolicies` gives it.
    AdminSetPolicy {
        account: String,
        policy: String,
        value: Value,
    },
    /// The org's mail domains, with the DNS records each needs and what was found.
    AdminDomains { account: String },
    /// Adds a mail domain.
    AdminAddDomain { account: String, name: String },
    /// Looks a domain's DNS records up again.
    AdminCheckDomain { account: String, name: String },
    /// Removes a mail domain.
    AdminRemoveDomain { account: String, name: String },
    /// The org's outside addresses.
    AdminAddresses { account: String },
    /// Gives a person, or a mailbox, an outside address.
    AdminAddAddress {
        account: String,
        address: String,
        user: Option<String>,
        mailbox: Option<String>,
    },
    /// Chooses the outside address its mailbox's mail goes out from.
    AdminSendFrom { account: String, address: String },
    /// Takes an outside address away.
    AdminRemoveAddress { account: String, address: String },
    /// Makes a shared mailbox, such as `support@`, which a group's members read and answer:
    /// its id, once the server has made it.
    AdminCreateMailbox {
        account: String,
        address: String,
        name: String,
        group: String,
    },
    /// Changes a shared mailbox: its address, its name, the group that reads it, whether
    /// customers' mail to it becomes tickets, and the key the tickets are numbered after.
    /// What is left out stays as it is.
    #[serde(rename_all = "camelCase")]
    AdminUpdateMailbox {
        account: String,
        mailbox: String,
        address: Option<String>,
        name: Option<String>,
        group: Option<String>,
        support: Option<bool>,
        ticket_key: Option<String>,
    },
    /// A page of the audit log, newest first. Times are RFC 3339.
    AdminAudit {
        account: String,
        before: Option<u64>,
        limit: Option<u32>,
        actor: Option<String>,
        action: Option<String>,
        object: Option<String>,
        from: Option<String>,
        to: Option<String>,
        text: Option<String>,
        #[serde(default)]
        export: bool,
    },
    /// Has the server walk the audit chain.
    AdminAuditChain { account: String },
    /// The org's requests for emergency access, newest first.
    AdminEmergency { account: String },
    /// Asks for emergency access to an object.
    AdminRequestEmergency {
        account: String,
        object: String,
        reason: String,
        hours: Option<u32>,
    },
    /// Approves or refuses a request that waits.
    AdminDecideEmergency {
        account: String,
        request: String,
        approve: bool,
    },
    /// Takes back a request that waits, or closes open access.
    AdminEndEmergency { account: String, request: String },
    /// The org's health in numbers: waiting jobs, what is stored, the search index.
    AdminHealth { account: String },
    /// The server's version, and the release that waits for it.
    AdminVersion { account: String },
    /// Changes the org's name.
    AdminRenameOrg { account: String, name: String },
    /// Has the server upgraded to `version` (decision 0200).
    AdminUpgrade { account: String, version: String },
    /// The instance's backups: their settings, the newest, and what needs someone.
    AdminBackups { account: String },
    /// Changes the backups' settings. `secret` is the bucket's, when it changes.
    #[serde(rename_all = "camelCase")]
    AdminSetBackups {
        account: String,
        every_hours: u8,
        at_hour: u8,
        time_zone: String,
        keep_days: u16,
        place: Place,
        secret: Option<String>,
    },
    /// Asks for a backup now.
    AdminBackUpNow { account: String },
    /// The org's jobs that failed too often and stopped.
    AdminJobs { account: String },
    /// Runs a stopped job again.
    AdminRetryJob { account: String, job: String },
}

/// Where backups go, as the app says it.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Place {
    Folder,
    #[serde(rename_all = "camelCase")]
    S3 {
        bucket: String,
        region: String,
        endpoint: Option<String>,
        access_key_id: String,
    },
}

/// Whether `op` is one of these.
pub(crate) fn asks(op: &str) -> bool {
    op.starts_with("admin")
}

/// `value` with its keys in camel case, all the way down, but for what is under `details`.
fn camel(value: Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(camel).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .into_iter()
                .map(|(key, value)| {
                    let value = if key == "details" {
                        value
                    } else {
                        camel(value)
                    };
                    (camel_key(&key), value)
                })
                .collect::<Map<String, Value>>(),
        ),
        other => other,
    }
}

fn camel_key(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let mut upper = false;
    for c in key.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// What the server answered, for the app.
fn said(value: &impl serde::Serialize) -> Result<Value, Failure> {
    serde_json::to_value(value)
        .map(camel)
        .map_err(|error| Failure::not_allowed(format!("not an answer: {error}")))
}

/// Waits until the server has taken the change this device queued to `object`, as making a
/// space is queued like any change to content, and fails if it refused it.
async fn sent(account: &Account, object: &str) -> Result<(), Failure> {
    for _ in 0..SENT_TRIES {
        let waiting = account
            .outbox()
            .await?
            .iter()
            .any(|entry| entry.object == object && entry.status == OutboxStatus::Pending);
        if !waiting {
            let undone = account.take_undone(Some(object.to_owned())).await?;
            return match undone.first() {
                None => Ok(()),
                Some(undone) => Err(Failure {
                    kind: FailureKind::Refused,
                    message: match &undone.refusal {
                        Refusal::Denied { verb } => format!("you may not {verb}"),
                        Refusal::Invalid { errors } => errors.join("; "),
                        Refusal::Refused { reason } => reason.clone(),
                        _ => "the server refused it".to_owned(),
                    },
                }),
            };
        }
        tokio::time::sleep(SENT_PAUSE).await;
    }
    Err(Failure {
        kind: FailureKind::Unreachable,
        message: "the server has not answered yet".to_owned(),
    })
}

/// The id of the shared mailbox at `address`, once this device's directory lists it: the
/// server sends the directory again after a mailbox is made.
async fn listed(account: &Account, address: &str) -> Result<String, Failure> {
    for _ in 0..SENT_TRIES {
        let found = account.directory().await?.and_then(|directory| {
            directory
                .mailboxes
                .into_iter()
                .find(|m| m.user.is_none() && m.address.as_deref() == Some(address))
        });
        if let Some(mailbox) = found {
            return Ok(mailbox.id);
        }
        tokio::time::sleep(SENT_PAUSE).await;
    }
    Err(Failure {
        kind: FailureKind::Unreachable,
        message: "the mailbox was made, but this device has not heard of it yet".to_owned(),
    })
}

/// How often, and how many times, [`sent`] and [`listed`] look: half a minute in all.
const SENT_PAUSE: std::time::Duration = std::time::Duration::from_millis(100);
const SENT_TRIES: u32 = 300;

/// A policy by the name the app uses, set to `value`.
fn policy(name: &str, value: &Value) -> Result<PolicyValue, Failure> {
    let wrong = || Failure::not_allowed(format!("{value} is not a value of the policy {name}"));
    let on = || value.as_bool().ok_or_else(wrong);
    let word = || value.as_str().map(str::to_owned).ok_or_else(wrong);
    // A number, or null for none.
    let days = || match value {
        Value::Null => Ok(None),
        other => other
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n > 0)
            .map(Some)
            .ok_or_else(wrong),
    };
    Ok(match name {
        "deviceApproval" => PolicyValue::DeviceApproval(on()?),
        "softwareKeys" => PolicyValue::SoftwareKeys(on()?),
        "maxDevices" => PolicyValue::MaxDevices(days()?),
        "spaceCreation" => PolicyValue::SpaceCreation(word()?),
        "externalMail" => PolicyValue::ExternalMail(word()?),
        "externalPreviews" => PolicyValue::ExternalPreviews(on()?),
        "mailReceipts" => PolicyValue::MailReceipts(on()?),
        "emergencyApproval" => PolicyValue::EmergencyApproval(on()?),
        "mobilePush" => PolicyValue::MobilePush(on()?),
        "trashDays" => PolicyValue::TrashDays(days()?.ok_or_else(wrong)?),
        "wipeDays" => PolicyValue::WipeDays(days()?),
        "startedHidden" => PolicyValue::StartedHidden(on()?),
        _ => return Err(Failure::not_allowed(format!("no policy {name}"))),
    })
}

fn moment(given: Option<&str>) -> Result<Option<OffsetDateTime>, Failure> {
    given
        .map(|at| {
            OffsetDateTime::parse(at, &Rfc3339)
                .map_err(|_| Failure::not_allowed(format!("{at:?} is not a time")))
        })
        .transpose()
}

/// Answers one of these requests.
#[expect(
    clippy::too_many_lines,
    reason = "one arm for each request, each a call"
)]
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::AdminPeople { account: id } => said(&account(&id)?.people().await?),
        Request::AdminInvite { account: id, name } => {
            let account = account(&id)?;
            let invited = account.invite(&name).await?;
            let invitation = account
                .invitation(&invited.code, invited.expires_at)
                .await?;
            Ok(json!({ "user": invited.user, "invitation": invitation }))
        }
        Request::AdminIssueCode {
            account: id,
            person,
        } => {
            let account = account(&id)?;
            let code = account.issue_code(&person).await?;
            Ok(json!(
                account.invitation(&code.code, code.expires_at).await?
            ))
        }
        Request::AdminWithdrawCode {
            account: id,
            person,
        } => Ok(json!(account(&id)?.withdraw_code(&person).await?)),
        Request::AdminSetActive {
            account: id,
            person,
            active,
        } => {
            account(&id)?.set_person_active(&person, active).await?;
            Ok(Value::Null)
        }
        Request::AdminSetRole {
            account: id,
            person,
            role,
            held,
        } => {
            account(&id)?.set_org_role(&person, &role, held).await?;
            Ok(Value::Null)
        }
        Request::AdminCreateGroup { account: id, name } => {
            Ok(json!(account(&id)?.create_group(&name).await?))
        }
        Request::AdminSetGroupMember {
            account: id,
            group,
            member,
            member_of,
        } => {
            account(&id)?
                .set_group_member(&group, &member, member_of)
                .await?;
            Ok(Value::Null)
        }
        Request::AdminOffboard {
            account: id,
            person,
            successor,
            hand_over,
        } => said(
            &account(&id)?
                .offboard(&person, successor.as_deref(), hand_over)
                .await?,
        ),
        Request::AdminDevices { account: id } => said(&account(&id)?.all_devices().await?),
        Request::AdminApproveDevice {
            account: id,
            device,
        } => {
            account(&id)?.approve_device(&device).await?;
            Ok(Value::Null)
        }
        Request::AdminRevokeDevice {
            account: id,
            device,
        } => {
            account(&id)?.revoke_device(&device).await?;
            Ok(Value::Null)
        }
        Request::AdminSpaces { account: id } => said(&account(&id)?.console_spaces().await?),
        Request::AdminCreateSpace {
            account: id,
            name,
            description,
            restricted,
        } => {
            let account = account(&id)?;
            let space = account
                .create_space(&name, description.as_deref(), restricted)
                .await?;
            // The console goes on to name its Managers, which the server does: so the space
            // is there before this answers.
            sent(&account, &space).await?;
            Ok(json!(space))
        }
        Request::AdminAppointManager {
            account: id,
            space,
            principal,
        } => {
            account(&id)?.appoint_manager(&space, &principal).await?;
            Ok(Value::Null)
        }
        Request::AdminDismissManager {
            account: id,
            space,
            principal,
        } => {
            account(&id)?.dismiss_manager(&space, &principal).await?;
            Ok(Value::Null)
        }
        Request::AdminArchiveSpace {
            account: id,
            space,
            archived,
        } => {
            account(&id)?.archive_space(&space, archived).await?;
            Ok(Value::Null)
        }
        Request::AdminPolicies { account: id } => said(&account(&id)?.policies().await?),
        Request::AdminSetPolicy {
            account: id,
            policy: name,
            value,
        } => {
            account(&id)?.set_policy(policy(&name, &value)?).await?;
            Ok(Value::Null)
        }
        Request::AdminDomains { account: id } => said(&account(&id)?.mail_domains().await?),
        Request::AdminAddDomain { account: id, name } => {
            said(&account(&id)?.add_mail_domain(&name).await?)
        }
        Request::AdminCheckDomain { account: id, name } => {
            said(&account(&id)?.check_mail_domain(&name).await?)
        }
        Request::AdminRemoveDomain { account: id, name } => {
            account(&id)?.remove_mail_domain(&name).await?;
            Ok(Value::Null)
        }
        Request::AdminAddresses { account: id } => said(&account(&id)?.mail_addresses().await?),
        Request::AdminAddAddress {
            account: id,
            address,
            user,
            mailbox,
        } => {
            let target = match (&user, &mailbox) {
                (Some(user), None) => AddressFor::User(user),
                (None, Some(mailbox)) => AddressFor::Mailbox(mailbox),
                _ => {
                    return Err(Failure::not_allowed(
                        "an address is a person's or a mailbox's".to_owned(),
                    ));
                }
            };
            said(&account(&id)?.add_mail_address(&address, target).await?)
        }
        Request::AdminSendFrom {
            account: id,
            address,
        } => said(&account(&id)?.send_mail_from(&address).await?),
        Request::AdminRemoveAddress {
            account: id,
            address,
        } => {
            account(&id)?.remove_mail_address(&address).await?;
            Ok(Value::Null)
        }
        Request::AdminCreateMailbox {
            account: id,
            address,
            name,
            group,
        } => {
            let account = account(&id)?;
            let at = address.trim().trim_matches('@').to_lowercase();
            // The action is about nothing there is yet: an id of its own, to wait for it by.
            let change = scribant_client_core::chat::new_id();
            account
                .act(
                    scribant_client_core::mail::APP,
                    "mailbox.create",
                    Some(&change),
                    json!({ "address": at, "name": name.trim(), "group": group }),
                )
                .await?;
            sent(&account, &change).await?;
            // The console goes on to give it an address and turn support on, by its id,
            // which the directory has once the server's word of it has arrived.
            Ok(json!(listed(&account, &at).await?))
        }
        Request::AdminUpdateMailbox {
            account: id,
            mailbox,
            address,
            name,
            group,
            support,
            ticket_key,
        } => {
            let account = account(&id)?;
            let mut input = json!({ "mailbox": mailbox });
            if let Some(address) = address {
                input["address"] = json!(address.trim().trim_matches('@').to_lowercase());
            }
            if let Some(name) = name {
                input["name"] = json!(name.trim());
            }
            if let Some(group) = group {
                input["group"] = json!(group);
            }
            if let Some(support) = support {
                input["support"] = json!(support);
            }
            if let Some(key) = ticket_key {
                input["ticket_key"] = json!(key.trim());
            }
            account
                .act(
                    scribant_client_core::mail::APP,
                    "mailbox.update",
                    Some(&mailbox),
                    input,
                )
                .await?;
            sent(&account, &mailbox).await?;
            Ok(Value::Null)
        }
        Request::AdminAudit {
            account: id,
            before,
            limit,
            actor,
            action,
            object,
            from,
            to,
            text,
            export,
        } => {
            let query = AuditQuery {
                before,
                limit: limit.unwrap_or(0),
                actor,
                action,
                object,
                from: moment(from.as_deref())?,
                to: moment(to.as_deref())?,
                text,
                export,
            };
            said(&account(&id)?.audit_log(query).await?)
        }
        Request::AdminAuditChain { account: id } => said(&account(&id)?.audit_chain().await?),
        Request::AdminEmergency { account: id } => said(&account(&id)?.emergency_requests().await?),
        Request::AdminRequestEmergency {
            account: id,
            object,
            reason,
            hours,
        } => said(
            &account(&id)?
                .request_emergency(&object, &reason, hours)
                .await?,
        ),
        Request::AdminDecideEmergency {
            account: id,
            request,
            approve,
        } => said(&account(&id)?.decide_emergency(&request, approve).await?),
        Request::AdminEndEmergency {
            account: id,
            request,
        } => said(&account(&id)?.end_emergency(&request).await?),
        Request::AdminHealth { account: id } => said(&account(&id)?.health().await?),
        Request::AdminVersion { account: id } => said(&account(&id)?.server_version().await?),
        Request::AdminRenameOrg { account: id, name } => {
            said(&account(&id)?.rename_org(&name).await?)
        }
        Request::AdminUpgrade {
            account: id,
            version,
        } => said(&account(&id)?.upgrade_server(&version).await?),
        Request::AdminBackups { account: id } => {
            let backups = account(&id)?.backups().await?;
            // Whether its service runs and what needs someone are worked out from the rest.
            let mut answer = said(&backups)?;
            if let Value::Object(fields) = &mut answer {
                fields.insert("serviceRunning".into(), json!(backups.service_running()));
                fields.insert("warnings".into(), said(&backups.warnings())?);
            }
            Ok(answer)
        }
        Request::AdminSetBackups {
            account: id,
            every_hours,
            at_hour,
            time_zone,
            keep_days,
            place,
            secret,
        } => {
            let place = match place {
                Place::Folder => BackupPlace::Folder,
                Place::S3 {
                    bucket,
                    region,
                    endpoint,
                    access_key_id,
                } => BackupPlace::S3 {
                    bucket,
                    region,
                    endpoint,
                    access_key_id,
                },
            };
            let settings = BackupSettings {
                every_hours,
                at_hour,
                time_zone,
                keep_days,
                place,
            };
            account(&id)?.set_backups(settings, secret).await?;
            Ok(Value::Null)
        }
        Request::AdminBackUpNow { account: id } => {
            account(&id)?.back_up_now().await?;
            Ok(Value::Null)
        }
        Request::AdminJobs { account: id } => said(&account(&id)?.parked_jobs().await?),
        Request::AdminRetryJob { account: id, job } => {
            account(&id)?.retry_job(&job).await?;
            Ok(Value::Null)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys become camel case all the way down; an audit row's `details` are the log's own.
    #[test]
    fn answers_are_in_camel_case_but_for_an_audit_rows_details() {
        let answer = camel(json!([{
            "last_seen_at": "x",
            "pending_code": { "expires_at": "y" },
            "details": { "expires_at": 1, "claims_handed": 2 },
            "id": "z",
        }]));
        assert_eq!(
            answer,
            json!([{
                "lastSeenAt": "x",
                "pendingCode": { "expiresAt": "y" },
                "details": { "expires_at": 1, "claims_handed": 2 },
                "id": "z",
            }])
        );
        assert_eq!(camel_key("access_key_id"), "accessKeyId");
    }

    /// A policy takes only a value of its own kind.
    #[test]
    fn a_policy_takes_a_value_of_its_kind() {
        assert_eq!(
            policy("deviceApproval", &json!(true)).unwrap(),
            PolicyValue::DeviceApproval(true)
        );
        assert_eq!(
            policy("maxDevices", &Value::Null).unwrap(),
            PolicyValue::MaxDevices(None)
        );
        assert_eq!(
            policy("wipeDays", &json!(60)).unwrap(),
            PolicyValue::WipeDays(Some(60))
        );
        assert_eq!(
            policy("externalMail", &json!("admins")).unwrap(),
            PolicyValue::ExternalMail("admins".into())
        );
        for (name, value) in [
            ("deviceApproval", json!("on")),
            ("maxDevices", json!(0)),
            ("trashDays", Value::Null),
            ("spaceCreation", json!(true)),
            ("updateDelay", json!(1)),
        ] {
            assert!(policy(name, &value).is_err(), "{name} {value}");
        }
    }
}
