//! What the app can ask of Mail (spec 8.3). Its lists and conversations are live queries,
//! read and watched like any other; these are what the person does to their mail.

use base64::Engine as _;
use scribant_client_core::Client;
use scribant_client_core::mail::Composed;
use scribant_formats::markdown;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::protocol::Failure;

/// A request about an account's mail, by its `op`.
#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    /// Makes the user's own mailbox, which opening Mail does once.
    OpenMailbox { account: String },
    /// Sends mail: as the draft it was, which it clears, or as new. Its id, which it has at
    /// once; it shows as pending until Mail has sent it.
    SendMail {
        account: String,
        /// The draft it was; a request's own `id` says which request it is.
        #[serde(default)]
        draft: Option<String>,
        mail: Composed,
        /// Its body written as Markdown, in place of `mail.body`.
        #[serde(default)]
        text: Option<String>,
    },
    /// Keeps a draft, or a new one, on every device of the user's; with `sendAt`, an RFC 3339
    /// time, the server sends it then. The draft's id.
    #[serde(rename_all = "camelCase")]
    SaveMailDraft {
        account: String,
        #[serde(default)]
        draft: Option<String>,
        mail: Composed,
        #[serde(default)]
        text: Option<String>,
        #[serde(default)]
        send_at: Option<String>,
    },
    /// Deletes a draft.
    ClearMailDraft { account: String, draft: String },
    /// Discards mail that was refused, or that waits for a file that stopped uploading.
    DiscardMail { account: String, change: String },
    /// Marks items read, or unread.
    MarkMailRead {
        account: String,
        items: Vec<String>,
        read: bool,
    },
    /// Stars an item, or takes its star off.
    StarMail {
        account: String,
        item: String,
        on: bool,
    },
    /// Files items in a mailbox: `inbox`, `archive`, `trash`, `deleted`, or a folder's id.
    FileMail {
        account: String,
        items: Vec<String>,
        mailbox: String,
        folder: String,
    },
    /// Puts one of the user's labels on an item, or takes it off.
    LabelMail {
        account: String,
        item: String,
        label: String,
        on: bool,
    },
    /// Approves or declines an item that asks for it. The answer is final.
    DecideMail {
        account: String,
        item: String,
        approve: bool,
    },
    /// Claims an item in a role mailbox, or lets it go.
    ClaimMail {
        account: String,
        item: String,
        mailbox: String,
        on: bool,
    },
    /// Marks an item the user claimed done, or not.
    MailDone {
        account: String,
        item: String,
        mailbox: String,
        done: bool,
    },
    /// The sanitised HTML of an item from outside, or null if it has none.
    MailHtml { account: String, item: String },
    /// A remote image an item from outside names, fetched by the server: its media type, and
    /// its bytes in base64.
    MailImage {
        account: String,
        item: String,
        url: String,
    },
    /// Whether remote images in mail from a domain load without asking.
    SetMailImages {
        account: String,
        domain: String,
        always: bool,
    },
}

/// Mail with its body from Markdown, when it was written so.
fn written(mut mail: Composed, text: Option<String>) -> Result<Composed, Failure> {
    if let Some(text) = text {
        // A draft may have no words yet.
        mail.body = if text.trim().is_empty() {
            None
        } else {
            Some(
                markdown::typed_to_rich_text(&text, &[])
                    .map_err(|error| Failure::not_allowed(error.to_string()))?,
            )
        };
    }
    Ok(mail)
}

/// Whether `op` is one of Mail's.
pub(crate) fn asks(op: &str) -> bool {
    op.to_ascii_lowercase().contains("mail")
}

/// Answers one request about mail.
pub(crate) async fn answer(client: &Client, request: Value) -> Result<Value, Failure> {
    let request: Request = serde_json::from_value(request)
        .map_err(|error| Failure::not_allowed(format!("not a request: {error}")))?;
    let account = |id: &str| client.account(id).map_err(Failure::from);
    match request {
        Request::OpenMailbox { account: id } => account(&id)?.open_mailbox().await?,
        Request::SendMail {
            account: id,
            draft,
            mail,
            text,
        } => {
            let mail = written(mail, text)?;
            return Ok(json!(
                account(&id)?.send_mail(draft.as_deref(), &mail).await?
            ));
        }
        Request::SaveMailDraft {
            account: id,
            draft,
            mail,
            text,
            send_at,
        } => {
            let mail = written(mail, text)?;
            return Ok(json!(
                account(&id)?
                    .save_mail_draft(draft.as_deref(), &mail, send_at.as_deref())
                    .await?
            ));
        }
        Request::ClearMailDraft { account: id, draft } => {
            account(&id)?.clear_mail_draft(&draft).await?;
        }
        Request::DiscardMail {
            account: id,
            change,
        } => account(&id)?.discard(&change).await?,
        Request::MarkMailRead {
            account: id,
            items,
            read,
        } => account(&id)?.mark_mail_read(&items, read).await?,
        Request::StarMail {
            account: id,
            item,
            on,
        } => account(&id)?.star_mail(&item, on).await?,
        Request::FileMail {
            account: id,
            items,
            mailbox,
            folder,
        } => account(&id)?.file_mail(&items, &mailbox, &folder).await?,
        Request::LabelMail {
            account: id,
            item,
            label,
            on,
        } => account(&id)?.label_mail(&item, &label, on).await?,
        Request::DecideMail {
            account: id,
            item,
            approve,
        } => account(&id)?.decide_mail(&item, approve).await?,
        Request::ClaimMail {
            account: id,
            item,
            mailbox,
            on,
        } => account(&id)?.claim_mail(&item, &mailbox, on).await?,
        Request::MailDone {
            account: id,
            item,
            mailbox,
            done,
        } => account(&id)?.mail_done(&item, &mailbox, done).await?,
        Request::MailHtml { account: id, item } => {
            return Ok(json!(account(&id)?.mail_html(&item).await?));
        }
        Request::MailImage {
            account: id,
            item,
            url,
        } => {
            let (bytes, media_type) = account(&id)?.mail_image(&item, &url).await?;
            let data = base64::engine::general_purpose::STANDARD.encode(bytes);
            return Ok(json!({ "mediaType": media_type, "data": data }));
        }
        Request::SetMailImages {
            account: id,
            domain,
            always,
        } => account(&id)?.set_mail_images(&domain, always).await?,
    }
    Ok(Value::Null)
}
