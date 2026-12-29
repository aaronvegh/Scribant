//! Scribant's Mail app (spec 8.3, decisions 0065 and 0066): internal mail between people,
//! groups and role mailboxes, with folders, labels, stars, read receipts, approvals, claims in
//! role mailboxes, and delegates.
//!
//! It is built in, and does all its work through the SDK alone (spec 7.8, decision 0029). Its
//! types and annotation kinds are the platform's (`scribant_model::builtin`), and belong to it:
//! the store writes them only when this app is acting for someone (decision 0052), so the rules
//! below hold however a client calls.
//!
//! A mailbox is an address. Its audience, a group the platform keeps, reads what is addressed
//! to it: a person and their delegates, or a role mailbox's linked group (decision 0065). Every
//! item is stored once, in the org's Mail container.
//!
//! Every action takes JSON input and gives what it made or changed as JSON data:
//!
//! | Action | Input | Does |
//! | --- | --- | --- |
//! | `mailbox.open` | none | The user's own mailbox, made if it is new, and the Mail container |
//! | `mail.send` | `id`, `from`, `subject`, `body`, `to`, `cc`, `bcc`, `reply_to`, `importance`, `respond_by`, `approval`, `note` | Sends an item, or a reply; with `note`, an internal note in a ticket |
//! | `mail.read`, `mail.unread` | `item` | The user's read state; reading records a receipt for the sender |
//! | `mail.flag`, `mail.unflag` | `item` | Stars it, or not |
//! | `mail.file` | `item`, `mailbox`, `folder` | Files it in a mailbox: `inbox`, `archive`, `trash`, a folder, or `deleted` from the Trash |
//! | `mail.label`, `mail.unlabel` | `item`, `label` | One of the user's labels on it |
//! | `folder.save`, `folder.delete` | `id`, `name` | Makes, renames or deletes one of the user's folders |
//! | `label.save`, `label.delete` | `id`, `name` | The same for labels |
//! | `mail.approve`, `mail.decline` | `item` | A recipient's decision, once, in the audit log |
//! | `mail.claim`, `mail.release` | `item`, `mailbox` | Claims an item in a role mailbox, or lets it go |
//! | `mail.done` | `item`, `mailbox`, `done` | Marks the claimed item done, or not |
//! | `ticket.set` | `item`, `mailbox`, `status`, `priority` | Sets a ticket's status or priority (decision 0103) |
//! | `ticket.link`, `ticket.unlink` | `item`, `mailbox`, `issue` | Says a ticket reports an issue it can view, or no longer does (decision 0106) |
//! | `delegate.add`, `delegate.remove` | `delegate`, `mailbox` | The user's delegates; a delegate may take themselves off |
//! | `mailbox.create` | `address`, `name`, `group` | Makes a role mailbox (Owner or Admin) |
//! | `mailbox.update` | `mailbox`, `address`, `name`, `group` | Changes a role mailbox (Owner or Admin) |
//! | `draft.save`, `draft.clear` | `id`, the item's fields, `send_at` | The user's draft; with `send_at`, scheduled |
//! | `signature.save`, `signature.clear` | `mailbox`, `body` | The user's signature in a mailbox |
//! | `template.save`, `template.delete` | `id`, `name`, `subject`, `body` | The user's templates |
//! | `rule.save`, `rule.delete` | `id`, `from`, `subject`, `mailbox`, `folder`, `label`, `star`, `read` | A rule that files incoming mail |
//! | `away.set`, `away.clear` | `starts`, `ends`, `subject`, `body` | Out-of-office |
//! | `forwarding.set`, `forwarding.clear` | `to` | Sends the user's mail on |
//! | `held.release`, `held.delete` | `item` | Lets mail held in quarantine through, or deletes it, for everyone it reached |
//! | `images.always`, `images.ask` | `domain` | Whether the user loads remote images in mail from a domain without asking |
//!
//! When a scheduled draft falls due, Mail sends it as the user (decision 0067). When mail
//! reaches someone with rules, out-of-office or forwarding, the store marks it for them and the
//! platform calls Mail as them: their rules file it, and an out-of-office reply or a forwarded
//! copy is sent, never for mail Mail sent by itself.
//!
//! The rules it keeps: mail is sent from a mailbox whose audience holds the user; recipients are
//! people, groups and mailboxes, a person standing for their mailbox, and outside addresses,
//! each standing for its external contact, which the item names but which gains no access and
//! is told nothing (spec 4.8); mail is never changed or recalled once sent; `respond_by` is in the future; only a recipient decides on an approval,
//! once; one member of a role mailbox's group holds a claim at a time.

mod delivery;
mod held;
mod later;
mod mailboxes;
mod marks;
mod requests;
mod send;
mod settings;
mod tickets;

use scribant_sdk::{Action, App, BoxFuture, Due, Error, Object, Outcome, Result, Sdk, TypeName};

/// The app's manifest. Its types and kinds are built in, so it declares only who it is and
/// what it may reach: its own types and kinds, the Mail container, issues to read, which tickets
/// report (decision 0106), the directory, to address people and groups, and notifications.
pub const MANIFEST: &str = r#"
[plugin]
id        = "coldline.mail"
name      = "Mail"
version   = "1.0.0"
sdk       = "1"
publisher = "Scribant"

[scopes]
types     = { "coldline.mail.*" = ["read", "write"], "coldline.mail" = ["read"], "coldline.issues.issue" = ["read"] }
directory = "read"
notify    = true
"#;

/// The Mail app.
#[derive(Debug, Default, Clone, Copy)]
pub struct Mail;

/// The names Mail uses: its types and kinds.
pub(crate) mod names {
    pub(crate) const ITEM: &str = "coldline.mail.item";
    pub(crate) const READ: &str = "coldline.mail.read";
    pub(crate) const FLAG: &str = "coldline.mail.flag";
    pub(crate) const FILED: &str = "coldline.mail.filed";
    pub(crate) const LABELLED: &str = "coldline.mail.labelled";
    pub(crate) const FOLDER: &str = "coldline.mail.folder";
    pub(crate) const LABEL: &str = "coldline.mail.label";
    pub(crate) const APPROVAL: &str = "coldline.mail.approval";
    pub(crate) const CLAIM: &str = "coldline.mail.claim";
    pub(crate) const DRAFT: &str = "coldline.mail.draft";
    pub(crate) const SIGNATURE: &str = "coldline.mail.signature";
    pub(crate) const TEMPLATE: &str = "coldline.mail.template";
    pub(crate) const RULE: &str = "coldline.mail.rule";
    pub(crate) const AWAY: &str = "coldline.mail.away";
    pub(crate) const FORWARDING: &str = "coldline.mail.forwarding";
    pub(crate) const ANSWERED: &str = "coldline.mail.answered";
    pub(crate) const DELIVERY: &str = "coldline.mail.delivery";
    pub(crate) const RELEASED: &str = "coldline.mail.released";
    pub(crate) const DISCARDED: &str = "coldline.mail.discarded";
    pub(crate) const IMAGES: &str = "coldline.mail.images";
    pub(crate) const TICKET: &str = "coldline.mail.ticket";
}

/// A name Mail knows is valid.
pub(crate) fn name(text: &str) -> Result<TypeName> {
    text.parse().map_err(|_| {
        // The names are constants here, so this is a bug, not the user's doing.
        Error::Failed
    })
}

/// A mail item the user can see, by the id in `field`.
pub(crate) async fn item(sdk: &Sdk, input: &scribant_sdk::Value, field: &str) -> Result<Object> {
    let object = sdk
        .objects()
        .get(scribant_sdk::input::id(input, field)?)
        .await?;
    if object.type_ref.name.as_str() == names::ITEM {
        Ok(object)
    } else {
        Err(Error::Refused(format!("`{field}` is not mail")))
    }
}

/// The current time, as the datetime fields store it.
pub(crate) fn now(sdk: &Sdk) -> Result<String> {
    sdk.context()
        .now
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|_| Error::Failed)
}

impl App for Mail {
    fn manifest(&self) -> &'static str {
        MANIFEST
    }

    fn on_action<'a>(&'a self, sdk: &'a Sdk, action: &'a Action) -> BoxFuture<'a, Result<Outcome>> {
        Box::pin(async move {
            let input = &action.input;
            let data = match action.name.as_str() {
                "mailbox.open" => mailboxes::open(sdk).await?,
                "mailbox.create" => mailboxes::create(sdk, input).await?,
                "mailbox.update" => mailboxes::update(sdk, input).await?,
                "delegate.add" => mailboxes::delegate(sdk, input, true).await?,
                "delegate.remove" => mailboxes::delegate(sdk, input, false).await?,
                "mail.send" => send::send(sdk, input).await?,
                "mail.read" => marks::read(sdk, input, true).await?,
                "mail.unread" => marks::read(sdk, input, false).await?,
                "mail.flag" => marks::flag(sdk, input, true).await?,
                "mail.unflag" => marks::flag(sdk, input, false).await?,
                "mail.file" => marks::file(sdk, input).await?,
                "mail.label" => marks::label(sdk, input, true).await?,
                "mail.unlabel" => marks::label(sdk, input, false).await?,
                "folder.save" => marks::save_box(sdk, input, marks::Tag::Folder).await?,
                "folder.delete" => marks::delete_box(sdk, input, marks::Tag::Folder).await?,
                "label.save" => marks::save_box(sdk, input, marks::Tag::Label).await?,
                "label.delete" => marks::delete_box(sdk, input, marks::Tag::Label).await?,
                "mail.approve" => requests::decide(sdk, input, true).await?,
                "mail.decline" => requests::decide(sdk, input, false).await?,
                "mail.claim" => requests::claim(sdk, input).await?,
                "mail.release" => requests::release(sdk, input).await?,
                "mail.done" => requests::done(sdk, input).await?,
                "ticket.set" => tickets::set(sdk, input).await?,
                "ticket.link" => tickets::link(sdk, input, true).await?,
                "ticket.unlink" => tickets::link(sdk, input, false).await?,
                "draft.save" => later::save(sdk, input).await?,
                "draft.clear" => later::clear(sdk, input).await?,
                "signature.save" => settings::signature(sdk, input, true).await?,
                "signature.clear" => settings::signature(sdk, input, false).await?,
                "template.save" => settings::template(sdk, input, true).await?,
                "template.delete" => settings::template(sdk, input, false).await?,
                "rule.save" => settings::rule(sdk, input, true).await?,
                "rule.delete" => settings::rule(sdk, input, false).await?,
                "away.set" => settings::away(sdk, input, true).await?,
                "away.clear" => settings::away(sdk, input, false).await?,
                "forwarding.set" => settings::forwarding(sdk, input, true).await?,
                "forwarding.clear" => settings::forwarding(sdk, input, false).await?,
                "held.release" => held::release(sdk, input).await?,
                "held.delete" => held::delete(sdk, input).await?,
                "images.always" => held::images(sdk, input, true).await?,
                "images.ask" => held::images(sdk, input, false).await?,
                other => return Err(Error::Refused(format!("Mail has no action `{other}`"))),
            };
            Ok(Outcome::none().with_data(data))
        })
    }

    fn on_due<'a>(&'a self, sdk: &'a Sdk, due: &'a Due) -> BoxFuture<'a, Result<()>> {
        Box::pin(later::due(sdk, due))
    }
}
