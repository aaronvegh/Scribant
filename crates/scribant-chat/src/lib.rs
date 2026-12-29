//! Scribant's Chat app (spec 8.2, decisions 0052 and 0053): channels in spaces, direct
//! conversations, threads, reactions, pins and system notices.
//!
//! It is built in, and does all its work through the SDK alone (spec 7.8, decision 0029). Its
//! types and annotation kinds are the platform's (`scribant_model::builtin`), and belong to it:
//! the store writes them only when this app is acting for someone (decision 0052), so the rules
//! below hold however a client calls.
//!
//! Every action takes JSON input and gives the objects it made or changed as JSON data:
//!
//! | Action | Input | Does |
//! | --- | --- | --- |
//! | `channel.create` | `id`, `space`, `name`, `kind`, `topic`, `description` | Makes a channel; its creator joins it |
//! | `channel.update` | `channel`, `base`, `name`, `topic`, `description`, `mention_all` | Changes it; never its kind |
//! | `channel.archive`, `channel.unarchive` | `channel`, `base` | Makes it read-only, or not |
//! | `channel.join`, `channel.leave` | `channel` | Puts it in the user's list, or takes it out |
//! | `channel.add`, `channel.remove` | `channel`, `principal` | Grants or revokes a place in a private channel, or a poster in an announcement channel |
//! | `direct.open` | `participants`, `id` | Finds the conversation with exactly these people, or makes it |
//! | `message.post` | `id`, `conversation`, `body`, `attachments`, `also_in_channel` | Posts a message, or a reply to one, with its files attached |
//! | `message.edit` | `message`, `base`, `body`, `attachments` | Changes the author's own message, and the files it attaches |
//! | `message.delete` | `message`, `base` | Moves a message to the trash |
//! | `message.react`, `message.unreact` | `message`, `emoji` | The user's reaction |
//! | `message.pin`, `message.unpin` | `message` | Pins it in its conversation |
//! | `draft.save` | `on`, `body`, `attachments`, `send_at`, `send_id` | Keeps the user's draft in a conversation or thread; with a time, schedules it as message `send_id` |
//! | `draft.clear` | `on` | Drops it, and any message it would send |
//! | `reminder.set` | `message`, `at` | Reminds the user of a message then |
//! | `reminder.clear` | `message` | Forgets the reminder |
//! | `conversation.star`, `conversation.unstar` | `conversation` | Keeps it at the top of the user's list |
//! | `conversation.read` | `conversation`, `through` | The user has read it through that message |
//! | `message.save`, `message.unsave` | `message` | Keeps it in the user's saved list |
//!
//! When a scheduled draft or a reminder falls due, the platform calls the app for its holder
//! (decision 0056): it posts the message and clears the draft, or reminds them and clears the
//! reminder. A scheduled message that can no longer be posted stays a draft, and the user is
//! told.
//!
//! The rules it keeps: an archived channel is read-only; threads are one level deep;
//! `@channel` and `@here` need `chat.mention_all` or the channel's `mention_all`; only authors
//! edit, and authors or those with `manage` delete; system notices are its own and never
//! edited; a direct conversation's participants are fixed, and one set of people has one
//! conversation; nobody leaves or archives the org's #home channel (decision 0061).

mod channels;
mod direct;
mod later;
mod marks;
mod messages;

use scribant_sdk::{Action, App, BoxFuture, Due, Error, Outcome, Result, Sdk, TypeName};

/// The app's manifest. Its types and kinds are built in, so it declares only who it is and
/// what it may reach: its own types and kinds, the spaces that hold channels, the Direct
/// container, the directory, to check who a conversation is with, and notifications, to
/// remind people.
pub const MANIFEST: &str = r#"
[plugin]
id        = "coldline.chat"
name      = "Chat"
version   = "1.0.0"
sdk       = "1"
publisher = "Scribant"

[scopes]
types     = { "coldline.chat.*" = ["read", "write"], "coldline.space" = ["read"], "coldline.direct" = ["read"] }
directory = "read"
notify    = true
"#;

/// The Chat app.
#[derive(Debug, Default, Clone, Copy)]
pub struct Chat;

/// The names Chat uses: its types, kinds and roles.
pub(crate) mod names {
    pub(crate) const CHANNEL: &str = "coldline.chat.channel";
    pub(crate) const DIRECT: &str = "coldline.chat.direct";
    pub(crate) const MESSAGE: &str = "coldline.chat.message";
    pub(crate) const MEMBERSHIP: &str = "coldline.chat.membership";
    pub(crate) const REACTION: &str = "coldline.chat.reaction";
    pub(crate) const PIN: &str = "coldline.chat.pin";
    pub(crate) const DRAFT: &str = "coldline.chat.draft";
    pub(crate) const REMINDER: &str = "coldline.chat.reminder";
    pub(crate) const STARRED: &str = "coldline.chat.starred";
    pub(crate) const READ: &str = "coldline.chat.read";
    pub(crate) const SAVED: &str = "coldline.chat.saved";
    pub(crate) const CONTRIBUTOR: &str = "coldline.contributor";
    pub(crate) const MANAGER: &str = "coldline.manager";
    /// Named posters in announcement channels (decision 0052).
    pub(crate) const POSTER: &str = "coldline.chat.poster";
    /// The channel's verb for `@channel` and `@here` (decision 0052).
    pub(crate) const MENTION_ALL: &str = "chat.mention_all";
}

/// A name Chat knows is valid.
pub(crate) fn name(text: &str) -> Result<TypeName> {
    text.parse().map_err(|_| {
        // The names are constants here, so this is a bug, not the user's doing.
        Error::Failed
    })
}

impl App for Chat {
    fn manifest(&self) -> &'static str {
        MANIFEST
    }

    fn on_action<'a>(&'a self, sdk: &'a Sdk, action: &'a Action) -> BoxFuture<'a, Result<Outcome>> {
        Box::pin(async move {
            let input = &action.input;
            let data = match action.name.as_str() {
                "channel.create" => channels::create(sdk, input).await?,
                "channel.update" => channels::update(sdk, input).await?,
                "channel.archive" => channels::archive(sdk, input, true).await?,
                "channel.unarchive" => channels::archive(sdk, input, false).await?,
                "channel.join" => channels::join(sdk, input).await?,
                "channel.leave" => channels::leave(sdk, input).await?,
                "channel.add" => channels::add(sdk, input).await?,
                "channel.remove" => channels::remove(sdk, input).await?,
                "direct.open" => direct::open(sdk, input).await?,
                "message.post" => messages::post(sdk, input).await?,
                "message.edit" => messages::edit(sdk, input).await?,
                "message.delete" => messages::delete(sdk, input).await?,
                "message.react" => messages::react(sdk, input, true).await?,
                "message.unreact" => messages::react(sdk, input, false).await?,
                "message.pin" => messages::pin(sdk, input, true).await?,
                "message.unpin" => messages::pin(sdk, input, false).await?,
                "draft.save" => later::save(sdk, input).await?,
                "draft.clear" => later::clear(sdk, input).await?,
                "reminder.set" => later::remind(sdk, input).await?,
                "reminder.clear" => later::forget(sdk, input).await?,
                "conversation.star" => marks::star(sdk, input, true).await?,
                "conversation.unstar" => marks::star(sdk, input, false).await?,
                "conversation.read" => marks::read(sdk, input).await?,
                "message.save" => marks::save(sdk, input, true).await?,
                "message.unsave" => marks::save(sdk, input, false).await?,
                other => return Err(Error::Refused(format!("Chat has no action `{other}`"))),
            };
            Ok(Outcome::none().with_data(data))
        })
    }

    fn on_due<'a>(&'a self, sdk: &'a Sdk, due: &'a Due) -> BoxFuture<'a, Result<()>> {
        Box::pin(later::due(sdk, due))
    }
}
