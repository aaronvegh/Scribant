//! Sending mail (spec 8.3, decision 0066): from a mailbox the user is in, to people, groups and
//! mailboxes, as a new item or a reply, telling each recipient once.

use std::collections::{BTreeMap, BTreeSet};

use scribant_sdk::input;
use scribant_sdk::{
    Audience, EmailAddress, Error, Mailbox, Map, NewMessage, Object, PrincipalId, Reason, Result,
    Sdk, Value, json,
};

use crate::names::ITEM;

/// The most principals in one addressing field (decision 0065).
const MAX_RECIPIENTS: usize = 500;

/// The most people or groups one audience of a message may name (decision 0053).
const AUDIENCE_LIMIT: usize = 1000;

/// What a principal named in an addressing field is.
enum Addressee {
    /// A person, who stands for their personal mailbox.
    Person,
    /// A plain group, whose members each read it.
    Group,
    /// A mailbox's audience.
    Mailbox(Mailbox),
    /// An external contact (spec 4.8): named on the item, but with no mailbox here.
    Contact,
}

/// A recipient as given: someone in the org by their id, or an email address.
enum Recipient {
    Principal(PrincipalId),
    Address(EmailAddress),
}

/// An addressing field's recipients, if it is there: each a principal's id, or an email
/// address, which has an `@`.
fn recipients(input: &Value, field: &str) -> Result<Vec<Recipient>> {
    let items = match input.get(field) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(input::bad(field)),
    };
    items
        .iter()
        .map(|item| {
            let text = item.as_str().ok_or_else(|| input::bad(field))?;
            if text.contains('@') {
                EmailAddress::parse(text)
                    .map(Recipient::Address)
                    .map_err(|e| Error::Refused(format!("`{field}`: {e}")))
            } else {
                text.parse()
                    .map(Recipient::Principal)
                    .map_err(|_| input::bad(field))
            }
        })
        .collect()
}

/// Turns each email address in a draft's addressing fields into its contact's id, found or
/// made, as sending would: so a draft names its recipients as the item will.
pub(crate) async fn address_contacts(sdk: &Sdk, draft: &mut Map<String, Value>) -> Result<()> {
    for field in ["to", "cc", "bcc"] {
        let Some(given) = draft.get(field) else {
            continue;
        };
        let mut named = Vec::new();
        for recipient in recipients(&json!({ field: given }), field)? {
            named.push(match recipient {
                Recipient::Principal(principal) => principal,
                Recipient::Address(address) => match sdk.messaging().mailbox_at(&address).await? {
                    Some(mailbox) => mailbox.audience,
                    None => sdk.directory().contact(&address, None).await?.id,
                },
            });
        }
        draft.insert(field.into(), json!(named));
    }
    Ok(())
}

/// `field`'s people, groups, mailboxes and outside addresses, each as its principal: an
/// address on one of the org's domains as its mailbox, any other as its contact, found or made.
/// Also whether any was an outside address.
pub(crate) async fn addressed(
    sdk: &Sdk,
    input: &Value,
    field: &str,
) -> Result<(Vec<PrincipalId>, bool)> {
    let mut named = Vec::new();
    let mut outside = false;
    for recipient in recipients(input, field)? {
        named.push(match recipient {
            Recipient::Principal(principal) => principal,
            Recipient::Address(address) => {
                if let Some(mailbox) = sdk.messaging().mailbox_at(&address).await? {
                    mailbox.audience
                } else {
                    outside = true;
                    sdk.directory().contact(&address, None).await?.id
                }
            }
        });
    }
    Ok((named, outside))
}

/// Who may be addressed in the org: people with whether they are active, plain groups,
/// mailboxes by their audience, and the external contacts named so far.
struct Addresses {
    people: BTreeMap<PrincipalId, (String, bool)>,
    groups: BTreeSet<PrincipalId>,
    mailboxes: Vec<Mailbox>,
    contacts: BTreeSet<PrincipalId>,
}

impl Addresses {
    async fn load(sdk: &Sdk) -> Result<Self> {
        let people = sdk
            .directory()
            .people()
            .await?
            .into_iter()
            .map(|p| (p.id, (p.name, p.active)))
            .collect();
        let groups = sdk
            .directory()
            .groups()
            .await?
            .into_iter()
            .map(|g| g.id)
            .collect();
        let mailboxes = sdk.messaging().mailboxes().await?;
        Ok(Self {
            people,
            groups,
            mailboxes,
            contacts: BTreeSet::new(),
        })
    }

    /// Learns which of `given` are external contacts the user may name: the ids that are not
    /// people, groups or mailboxes, in one call.
    async fn learn_contacts(&mut self, sdk: &Sdk, given: &[Vec<Recipient>]) -> Result<()> {
        let unknown: Vec<PrincipalId> = given
            .iter()
            .flatten()
            .filter_map(|r| match r {
                Recipient::Principal(p) if self.of(*p).is_none() => Some(*p),
                _ => None,
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if !unknown.is_empty() {
            let known = sdk.directory().contacts(&unknown).await?;
            self.contacts.extend(known.into_iter().map(|c| c.id));
        }
        Ok(())
    }

    fn of(&self, principal: PrincipalId) -> Option<Addressee> {
        if self.people.contains_key(&principal) {
            Some(Addressee::Person)
        } else if self.groups.contains(&principal) {
            Some(Addressee::Group)
        } else if self.contacts.contains(&principal) {
            Some(Addressee::Contact)
        } else {
            self.mailboxes
                .iter()
                .find(|m| m.audience == principal)
                .cloned()
                .map(Addressee::Mailbox)
        }
    }

    /// What mail to `recipient` is addressed to: for an id, as [`Self::principal`]; for an
    /// email address, as [`Self::address`].
    async fn resolve(&mut self, sdk: &Sdk, recipient: Recipient) -> Result<PrincipalId> {
        match recipient {
            Recipient::Principal(principal) => self.principal(sdk, principal).await,
            Recipient::Address(address) => self.address(sdk, &address).await,
        }
    }

    /// What mail to an email address is addressed to: the mailbox with that address, if it is
    /// one of the org's own (spec 8.3); otherwise the external contact with it, found or made
    /// (spec 4.8).
    async fn address(&mut self, sdk: &Sdk, address: &EmailAddress) -> Result<PrincipalId> {
        if let Some(mailbox) = sdk.messaging().mailbox_at(address).await? {
            let audience = mailbox.audience;
            if !self.mailboxes.iter().any(|m| m.audience == audience) {
                self.mailboxes.push(mailbox);
            }
            return Ok(audience);
        }
        let contact = sdk.directory().contact(address, None).await?;
        self.contacts.insert(contact.id);
        Ok(contact.id)
    }

    /// What mail addressed to `principal` is addressed to: a person's mailbox's audience, made
    /// if they have none yet, or the group, audience or contact itself. A disabled person is
    /// refused.
    async fn principal(&mut self, sdk: &Sdk, principal: PrincipalId) -> Result<PrincipalId> {
        match self.of(principal) {
            Some(Addressee::Person) => {
                if let Some((name, false)) = self.people.get(&principal) {
                    return Err(Error::Refused(format!(
                        "{name} is disabled and receives no mail"
                    )));
                }
                if let Some(mailbox) = self.mailboxes.iter().find(|m| m.user == Some(principal)) {
                    return Ok(mailbox.audience);
                }
                let made = sdk.messaging().mailbox(principal).await?;
                let audience = made.audience;
                self.mailboxes.push(made);
                Ok(audience)
            }
            Some(Addressee::Group | Addressee::Mailbox(_) | Addressee::Contact) => Ok(principal),
            None => Err(Error::Refused(format!(
                "{principal} is not a person, group, mailbox or contact in the org"
            ))),
        }
    }

    /// Who to tell of mail addressed to `principal`: a person's mailbox's user, not their
    /// delegates; a role mailbox's linked group; a group itself. Nobody here is told of mail
    /// to an external contact, which has no mailbox here.
    fn told(&self, principal: PrincipalId) -> Option<PrincipalId> {
        match self.of(principal)? {
            Addressee::Person | Addressee::Group => Some(principal),
            Addressee::Mailbox(mailbox) => mailbox.user.or(mailbox.group),
            Addressee::Contact => None,
        }
    }
}

/// The three addressing fields, resolved, each principal in the first field that names it.
fn addressing(fields: [Vec<PrincipalId>; 3]) -> [Vec<PrincipalId>; 3] {
    let mut seen = BTreeSet::new();
    fields.map(|field| field.into_iter().filter(|p| seen.insert(*p)).collect())
}

/// The mailbox the item is sent from: `from`, or the user's own. The user must be in its
/// audience; owning the mailbox object is not enough (decision 0066).
async fn sender(sdk: &Sdk, input: &Value) -> Result<Mailbox> {
    let user = sdk.context().user;
    let Some(id) = input::optional_id(input, "from")? else {
        return sdk.messaging().mailbox(user).await;
    };
    let mailbox = crate::mailboxes::find(sdk, id, "from").await?;
    if sdk.directory().is_member(user, mailbox.audience).await? {
        // The mailbox of someone who has left is read by whoever it was handed to, and
        // nobody sends from it (spec 10.3).
        if let Some(owner) = mailbox.user
            && owner != user
            && sdk
                .directory()
                .people()
                .await?
                .iter()
                .any(|p| p.id == owner && !p.active)
        {
            return Err(Error::Denied {
                action: "send from the mailbox of someone who has left".into(),
            });
        }
        Ok(mailbox)
    } else {
        Err(Error::Denied {
            action: "send from this mailbox".into(),
        })
    }
}

/// The item answered, and the conversation a reply joins: the answered item's, or the
/// answered item itself when it starts one.
async fn answered(sdk: &Sdk, input: &Value) -> Result<Option<(Object, Value)>> {
    if input::optional_id(input, "reply_to")?.is_none() {
        return Ok(None);
    }
    let item = crate::item(sdk, input, "reply_to").await?;
    let conversation = item
        .body
        .get("conversation")
        .filter(|c| !c.is_null())
        .cloned()
        .unwrap_or_else(|| json!(item.id));
    Ok(Some((item, conversation)))
}

/// Mail checked and ready to post: its body and who to tell.
pub(crate) struct Prepared {
    body: Map<String, Value>,
    audiences: Vec<Audience>,
    /// The mailbox it is sent from.
    from: Mailbox,
    /// The item it answers.
    answered: Option<Object>,
    /// Whether it goes to anyone outside.
    outside: bool,
    /// The support mailbox, if it is an internal note there (decision 0103).
    note: Option<Mailbox>,
}

/// `mail.send`: sends an item, or a reply when `reply_to` names one, and clears the user's
/// draft with its id (decision 0067). Posting is idempotent by `id`, which the client chose.
pub(crate) async fn send(sdk: &Sdk, input: &Value) -> Result<Value> {
    let item = send_as(sdk, input, None).await?;
    crate::later::forget_draft(sdk, item.id).await?;
    Ok(json!({ "item": item }))
}

/// Sends mail as `send` does, marked `auto` when the app sends it by itself (decision 0067).
pub(crate) async fn send_as(sdk: &Sdk, input: &Value, auto: Option<&str>) -> Result<Object> {
    let id = input::id(input, "id")?;
    let mut prepared = prepare(sdk, input).await?;
    if let Some(auto) = auto {
        prepared.body.insert("auto".into(), json!(auto));
    }
    let container = sdk.messaging().mail_container().await?;
    let posted = sdk
        .messaging()
        .post(NewMessage {
            id,
            type_name: crate::name(ITEM)?,
            parent: container.id,
            body: Value::Object(prepared.body),
            audiences: prepared.audiences,
            deliver: true,
        })
        .await?;
    // In a ticket: a note tells its assignee; a reply to the customer sets it waiting.
    if let Some(answered) = &prepared.answered {
        let root = crate::tickets::root(sdk, answered).await?;
        if let Some(mailbox) = &prepared.note {
            if let Some(ticket) = crate::tickets::ticket(sdk, &root, mailbox.id).await? {
                crate::tickets::tell_assignee(sdk, &root, mailbox, &ticket, "Internal note")
                    .await?;
            }
        } else if prepared.outside && prepared.from.user.is_none() {
            crate::tickets::replied(sdk, &root, prepared.from.id).await?;
        }
    }
    Ok(posted)
}

/// With `note`, the support mailbox of the internal note this is.
async fn note_of(
    sdk: &Sdk,
    input: &Value,
    reply: Option<&(Object, Value)>,
    addresses: &Addresses,
    [to, cc, bcc]: [&Vec<PrincipalId>; 3],
) -> Result<Option<Mailbox>> {
    if input::optional_bool(input, "note")? != Some(true) {
        return Ok(None);
    }
    let answered = reply.map(|(answered, _)| answered);
    note_mailbox(sdk, answered, addresses, to, cc.len() + bcc.len())
        .await
        .map(Some)
}

/// An internal note's mailbox (decision 0103): a note answers an item in a ticket, and is
/// written to the ticket's support mailbox alone, which the user is in, so only its people
/// read it, and nothing goes outside.
async fn note_mailbox(
    sdk: &Sdk,
    reply: Option<&Object>,
    addresses: &Addresses,
    to: &[PrincipalId],
    others: usize,
) -> Result<Mailbox> {
    let refused = || Error::Refused("a note is written to its ticket's mailbox alone".into());
    let Some(answered) = reply else {
        return Err(Error::Refused("a note answers mail in a ticket".into()));
    };
    let [only] = to else { return Err(refused()) };
    if others > 0 {
        return Err(refused());
    }
    let Some(Addressee::Mailbox(mailbox)) = addresses.of(*only) else {
        return Err(refused());
    };
    if !sdk
        .directory()
        .is_member(sdk.context().user, mailbox.audience)
        .await?
    {
        return Err(Error::Denied {
            action: "write notes in this mailbox".into(),
        });
    }
    let root = crate::tickets::root(sdk, answered).await?;
    if crate::tickets::ticket(sdk, &root, mailbox.id)
        .await?
        .is_none()
    {
        return Err(Error::Refused("a note answers mail in a ticket".into()));
    }
    Ok(mailbox)
}

/// Checks mail as sending it will, and builds it: the sender's mailbox, the recipients, the
/// item answered or forwarded, and the times. Recipients' mailboxes are made as needed.
pub(crate) async fn prepare(sdk: &Sdk, input: &Value) -> Result<Prepared> {
    let subject = input::text(input, "subject")?;
    let given = [
        recipients(input, "to")?,
        recipients(input, "cc")?,
        recipients(input, "bcc")?,
    ];
    for (field, list) in ["to", "cc", "bcc"].iter().zip(&given) {
        if list.len() > MAX_RECIPIENTS {
            return Err(Error::Refused(format!(
                "`{field}` names at most {MAX_RECIPIENTS} recipients"
            )));
        }
    }
    if let Some(at) = input::optional_time(input, "respond_by")?
        && at <= sdk.context().now
    {
        return Err(Error::Refused("`respond_by` is in the past".into()));
    }
    let from = sender(sdk, input).await?;
    let reply = answered(sdk, input).await?;

    let mut addresses = Addresses::load(sdk).await?;
    addresses.learn_contacts(sdk, &given).await?;
    let mut resolved: [Vec<PrincipalId>; 3] = Default::default();
    for (field, list) in resolved.iter_mut().zip(given) {
        for recipient in list {
            field.push(addresses.resolve(sdk, recipient).await?);
        }
    }
    let [to, cc, bcc] = addressing(resolved);
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return Err(Error::Refused("mail needs at least one recipient".into()));
    }
    let outside = [&to, &cc, &bcc]
        .into_iter()
        .flatten()
        .any(|p| matches!(addresses.of(*p), Some(Addressee::Contact)));
    let note = note_of(sdk, input, reply.as_ref(), &addresses, [&to, &cc, &bcc]).await?;

    let mut body = Map::new();
    body.insert("subject".into(), json!(subject));
    // Its files: attached as it is sent, so every recipient can open each one, or it is not
    // sent (decision 0076).
    if let Some(files) = input::optional_ids(input, "attachments")?
        && !files.is_empty()
    {
        body.insert("attachments".into(), json!(files));
    }
    if let Some(text) = input.get("body").filter(|b| !b.is_null()) {
        body.insert("body".into(), text.clone());
    }
    body.insert("from".into(), json!(from.audience));
    for (field, list) in [("to", &to), ("cc", &cc), ("bcc", &bcc)] {
        if !list.is_empty() {
            body.insert(field.into(), json!(list));
        }
    }
    if let Some((answered, conversation)) = &reply {
        body.insert("reply_to".into(), json!(answered.id));
        body.insert("conversation".into(), conversation.clone());
    }
    for field in ["importance", "respond_by"] {
        if let Some(value) = input::optional_text(input, field)? {
            body.insert(field.into(), json!(value));
        }
    }
    if let Some(approval) = input::optional_bool(input, "approval")? {
        body.insert("approval".into(), json!(approval));
    }
    if note.is_some() {
        body.insert("note".into(), json!(true));
    }

    if input::optional_id(input, "forwarded")?.is_some() {
        let original = crate::item(sdk, input, "forwarded").await?;
        body.insert("forwarded".into(), json!(original.id));
    }

    // A note tells only the ticket's assignee, once it is posted.
    let told: Vec<PrincipalId> = if note.is_some() {
        Vec::new()
    } else {
        to.iter()
            .chain(&cc)
            .chain(&bcc)
            .filter_map(|p| addresses.told(*p))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    };
    let audiences = told
        .chunks(AUDIENCE_LIMIT)
        .map(|chunk| Audience {
            reason: Reason::Mail,
            principals: chunk.to_vec(),
        })
        .collect();
    Ok(Prepared {
        body,
        audiences,
        from,
        answered: reply.map(|(answered, _)| answered),
        outside,
        note,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_principal_stays_in_the_first_field_that_names_it() {
        let [a, b, c] = [
            PrincipalId::generate(),
            PrincipalId::generate(),
            PrincipalId::generate(),
        ];
        let [to, cc, bcc] = addressing([vec![a, a], vec![b, a], vec![c, b]]);
        assert_eq!(to, [a]);
        assert_eq!(cc, [b]);
        assert_eq!(bcc, [c]);
    }
}
