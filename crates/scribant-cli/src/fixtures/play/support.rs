//! Support from outside, played: customers' mail sent in over SMTP and found on the device of
//! one of the mailbox's people, who then works the ticket through their own client.

use mail_builder::MessageBuilder;
use scribant_client_core::live::{LiveQuery, LiveResult};
use scribant_client_core::mail::{Composed, MailFolder};
use time::OffsetDateTime;

use super::super::eventually;
use super::super::outside;
use super::super::plan::{Act, WriteIn, domain_of};
use super::Player;

impl Player<'_> {
    pub(super) async fn support(
        &mut self,
        act: &Act,
        at: OffsetDateTime,
    ) -> anyhow::Result<Option<String>> {
        let Some(person) = self.team.people.get(act.by()) else {
            return Ok(None);
        };
        let account = &person.account;
        match act {
            Act::WriteIn(w) => self.write_in(w, at).await,
            Act::Answer {
                item,
                mailbox,
                text,
                note,
                ..
            } => {
                let (Some(item), Some(mailbox)) = (
                    self.made(*item).map(str::to_owned),
                    self.team.mailboxes.get(mailbox),
                ) else {
                    return Ok(None);
                };
                let Some(conversation) = self.conversations.get(&item).cloned() else {
                    return Ok(None);
                };
                let LiveResult::MailConversation(view) = account
                    .read(LiveQuery::MailConversation {
                        conversation: conversation.clone(),
                    })
                    .await?
                else {
                    return Ok(None);
                };
                let Some(answered) = view.items.iter().find(|i| i.id == item) else {
                    return Ok(None);
                };
                let to = if *note {
                    mailbox.audience.clone()
                } else {
                    answered.author.clone()
                };
                let mail = Composed {
                    from: Some(mailbox.id.clone()),
                    subject: super::super::plan::re(&answered.subject),
                    body: Some(self.team.body(text)?),
                    to: vec![to],
                    reply_to: Some(item),
                    note: *note,
                    ..Composed::default()
                };
                let sent = account.send_mail(None, &mail).await?;
                self.conversations.insert(sent.clone(), conversation);
                Ok(Some(sent))
            }
            Act::SetTicket {
                item,
                mailbox,
                status,
                priority,
                ..
            } => {
                let (Some(item), Some(mailbox)) =
                    (self.made(*item), self.team.mailboxes.get(mailbox))
                else {
                    return Ok(None);
                };
                account
                    .set_ticket(item, &mailbox.id, status.as_deref(), priority.as_deref())
                    .await?;
                Ok(None)
            }
            Act::LinkTicket {
                item,
                mailbox,
                issue,
                ..
            } => {
                let (Some(item), Some(issue), Some(mailbox)) = (
                    self.made(*item),
                    self.made(*issue),
                    self.team.mailboxes.get(mailbox),
                ) else {
                    return Ok(None);
                };
                self.caught_up(account, issue).await?;
                account
                    .link_ticket_issue(item, &mailbox.id, issue, true)
                    .await?;
                Ok(None)
            }
            Act::Release { item, .. } => {
                let Some(item) = self.made(*item) else {
                    return Ok(None);
                };
                account.release_held_mail(item).await?;
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    /// Sends a customer's mail in through the gateway, as their server would, and waits for
    /// it to reach the device of the mailbox's person who watches for it.
    async fn write_in(
        &mut self,
        w: &WriteIn,
        at: OffsetDateTime,
    ) -> anyhow::Result<Option<String>> {
        let domain = self.team.mail_domain.clone();
        let (Some(mailbox), Some(person)) =
            (self.team.mailboxes.get(&w.to), self.team.people.get(w.by))
        else {
            return Ok(None);
        };
        // Each team's customers are its own, writing to its own mailboxes (decision 0167).
        let naming = &self.team.naming;
        let to = format!("{}@{domain}", naming.address(&w.to));
        let from = naming.customer(&w.address);
        let id = format!(
            "{}@{}",
            scribant_client_core::chat::new_id(),
            domain_of(&from)?
        );
        let mut builder = MessageBuilder::new()
            .from((w.name.as_str(), from.as_str()))
            .to(to.as_str())
            .subject(w.subject.as_str())
            .date(at.unix_timestamp())
            .message_id(id.as_str())
            .text_body(naming.text(&w.text));
        let conversation = match w.conversation {
            Some(c) => match self.made(c) {
                Some(id) => Some(id.to_owned()),
                None => return Ok(None),
            },
            None => None,
        };
        if let Some(answered) = w.answers.and_then(|a| self.made(a)) {
            // The org's mail is known outside by its item's id, at the org's domain.
            let answered = format!("{answered}@{domain}");
            builder = builder.in_reply_to(answered.clone()).references(answered);
        }
        let message = builder.write_to_vec()?;
        let answer = outside::write_in(self.world.smtp()?, &from, &to, &message).await?;
        if !answer.starts_with("250") {
            self.refused.push(format!("mail from outside: {answer}"));
            return Ok(None);
        }
        let account = &person.account;
        let known = &self.conversations;
        let found = eventually("mail from outside on a device", || async {
            if w.held {
                let LiveResult::MailQuarantine(list) =
                    account.read(LiveQuery::MailQuarantine).await?
                else {
                    return Ok(None);
                };
                return Ok(list
                    .rows
                    .into_iter()
                    .find(|r| {
                        r.subject == w.subject
                            && r.to.contains(&mailbox.audience)
                            && !known.contains_key(&r.item)
                    })
                    .map(|r| (r.item.clone(), r.item)));
            }
            if let Some(conversation) = &conversation {
                let LiveResult::MailConversation(view) = account
                    .read(LiveQuery::MailConversation {
                        conversation: conversation.clone(),
                    })
                    .await?
                else {
                    return Ok(None);
                };
                return Ok(view
                    .items
                    .into_iter()
                    .find(|i| i.outside.is_some() && !known.contains_key(&i.id))
                    .map(|i| (i.id, conversation.clone())));
            }
            let LiveResult::MailList(list) = account
                .read(LiveQuery::MailList {
                    mailbox: mailbox.id.clone(),
                    folder: MailFolder::Inbox,
                })
                .await?
            else {
                return Ok(None);
            };
            Ok(list
                .rows
                .into_iter()
                .find(|r| r.subject == w.subject && !known.contains_key(&r.conversation))
                .map(|r| (r.conversation.clone(), r.conversation)))
        })
        .await?;
        let (item, conversation) = found;
        self.conversations.insert(item.clone(), conversation);
        Ok(Some(item))
    }
}
