//! Tickets that report issues (spec 8.3 and 8.11, decision 0106).
//!
//! A ticket names the issues it reports in its `issues`, which the mailbox's people set, and
//! which needs `view` on each issue, as any reference does. Each issue holds a
//! `coldline.mail.report` for each ticket that reports it, with the ticket's number and status,
//! so everyone who can view the issue sees how many customers wait on it, whether or not they
//! can read the mail. Scribant keeps the reports here, in the transaction that changes the
//! ticket; nobody sets or clears one.

use std::collections::BTreeSet;

use scribant_model::{AnnotationId, Object, ObjectId, builtin};
use serde_json::{Value, json};
use sqlx::Row;

use crate::error::{Result, StoreError};
use crate::journal::{AnnotationTag, Change, Reach};
use crate::objects::fetch;
use crate::write::Write;

/// The issues a ticket's value names.
fn issues_of(ticket: Option<&Value>) -> BTreeSet<ObjectId> {
    ticket
        .and_then(|t| t.get("issues"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|id| id.parse().ok())
        .collect()
}

/// The ticket's number as people say it: `SUPPORT-318`.
fn number(ticket: &Value) -> String {
    format!(
        "{}-{}",
        ticket
            .get("key")
            .and_then(Value::as_str)
            .unwrap_or("TICKET"),
        ticket.get("number").and_then(Value::as_u64).unwrap_or(0)
    )
}

impl Write {
    /// After the ticket on `root` in the mailbox `mailbox` changed from `before` to `after`
    /// (`None` when there was none, or it was cleared): each issue it reports holds its report,
    /// with its number and status, and an issue it no longer reports holds none.
    pub(crate) async fn follow_reports(
        &mut self,
        root: &Object,
        mailbox: &str,
        before: Option<&Value>,
        after: Option<&Value>,
    ) -> Result<()> {
        let was = issues_of(before);
        let now = issues_of(after);
        if was.is_empty() && now.is_empty() {
            return Ok(());
        }
        let key = format!("{mailbox}:{}", root.id);
        for issue in was.difference(&now) {
            self.clear_report(*issue, &key).await?;
        }
        let Some(ticket) = after else {
            return Ok(());
        };
        let value = json!({
            "item": root.id,
            "mailbox": mailbox,
            "ticket": number(ticket),
            "status": ticket.get("status").and_then(Value::as_str).unwrap_or("open"),
        });
        for issue in &now {
            self.set_report(*issue, &key, &value).await?;
        }
        Ok(())
    }

    /// Sets the report keyed `key` on `issue`, unless it already holds `value`. An issue that is
    /// gone holds nothing.
    async fn set_report(&mut self, issue: ObjectId, key: &str, value: &Value) -> Result<()> {
        let object = match fetch(&mut self.tx, issue).await {
            Ok(object) => object,
            Err(StoreError::NotFound(_)) => return Ok(()),
            Err(e) => return Err(e),
        };
        let kind = crate::annotations::kind_of(&self.registry, &builtin::mail_report())?;
        if !kind.on.contains(&object.type_ref.name) {
            return Ok(());
        }
        let (value, _) = kind.check_value(value)?;
        let row = sqlx::query(
            "INSERT INTO annotations AS a (org_id, id, object_id, kind, holder, key, shared, value, version, set_at, set_by) \
             VALUES ($1, $2, $3, $4, NULL, $5, true, $6, 1, $7, $8) \
             ON CONFLICT ON CONSTRAINT annotations_identity DO UPDATE \
             SET value = EXCLUDED.value, version = a.version + 1, set_at = EXCLUDED.set_at, set_by = EXCLUDED.set_by \
             WHERE a.value IS DISTINCT FROM EXCLUDED.value \
             RETURNING id",
        )
        .bind(self.ctx.org().as_uuid())
        .bind(AnnotationId::generate().as_uuid())
        .bind(object.id.as_uuid())
        .bind(kind.name.as_str())
        .bind(key)
        .bind(&value)
        .bind(self.now)
        .bind(self.ctx.actor().as_uuid())
        .fetch_optional(&mut *self.tx)
        .await?;
        let Some(row) = row else {
            // It held this already.
            return Ok(());
        };
        let id = AnnotationId::from_uuid(row.try_get("id")?);
        self.record_annotation(
            Change {
                kind: "annotation_set",
                object: Some(&object),
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "annotation": id, "kind": kind.name, "holder": null }),
            },
            AnnotationTag {
                id,
                private_to: None,
                holder: None,
            },
        )
        .await?;
        Ok(())
    }

    /// Clears the report keyed `key` on `issue`, if it holds one.
    async fn clear_report(&mut self, issue: ObjectId, key: &str) -> Result<()> {
        let object = match fetch(&mut self.tx, issue).await {
            Ok(object) => object,
            Err(StoreError::NotFound(_)) => return Ok(()),
            Err(e) => return Err(e),
        };
        let kind = builtin::mail_report();
        let cleared: Option<uuid::Uuid> = sqlx::query_scalar(
            "DELETE FROM annotations WHERE object_id = $1 AND kind = $2 AND holder IS NULL AND key = $3 RETURNING id",
        )
        .bind(object.id.as_uuid())
        .bind(kind.as_str())
        .bind(key)
        .fetch_optional(&mut *self.tx)
        .await?;
        let Some(id) = cleared.map(AnnotationId::from_uuid) else {
            return Ok(());
        };
        self.record_annotation(
            Change {
                kind: "annotation_cleared",
                object: Some(&object),
                principal: None,
                reach: Reach::None,
                properties: None,
                details: json!({ "annotation": id, "kind": kind, "holder": null }),
            },
            AnnotationTag {
                id,
                private_to: None,
                holder: None,
            },
        )
        .await?;
        Ok(())
    }
}
