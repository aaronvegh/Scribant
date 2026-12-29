//! The outbox (spec 5.7): every change is written to the local database first, shown at once
//! as pending, and sent in order when connected.
//!
//! - **Order.** Each change records the change before it on the same object (`after`), and
//!   waits for that one to commit before it is sent. A batch holds at most one change per
//!   object, so a batch never depends on its own results.
//! - **Rebasing.** A change made on top of the user's own earlier change was based on a version
//!   the earlier change had not yet produced. When the earlier one commits, the later one is
//!   rebased onto the version it made, so it does not conflict with the user's own write.
//! - **Refusals.** A refused change is never sent again (spec 5.7). Changes built on it are
//!   refused with it ([`Outcome::Blocked`]). What the person wrote keeps its refusal, shown
//!   in place until they send it again or delete it; every other refused change is dropped,
//!   and the server's version shows again (decision 0148).
//! - **Moves.** When the server answers a direct conversation started here with one the people
//!   already had, what was queued for the id chosen goes to theirs, and so does what is queued
//!   for that id later (spec 8.2, decision 0181).
//! - **Final.** A committed change stays, and stays shown, until the cursor reaches its
//!   sequence number: then the server's own copy, which has the change, is in the store
//!   (read-your-writes, spec 5.6).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use rusqlite::{OptionalExtension as _, params};
use scribant_model::names::TypeName;
use scribant_model::{Annotation, Object, ObjectId, Per, PrincipalId, State, TypeRegistry};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::error::{ClientError, Result};
use crate::mutation::{Mutation, Op, Outcome};
use crate::store::{LocalStore, storage, write};
use crate::view::{
    AnnotationView, ObjectState, ObjectView, OutboxEntryView, OutboxStatus, Refusal,
};

/// The most mutations in one batch (spec 5.13).
pub const MAX_BATCH: usize = 100;

/// One entry in the outbox.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The change.
    pub mutation: Mutation,
    /// The change before it on the same object, which it waits for.
    pub after: Option<Uuid>,
    /// What the server answered, if it has.
    pub outcome: Option<Outcome>,
    /// When it was made.
    pub created_at: OffsetDateTime,
}

fn uuid_from(bytes: &[u8]) -> Result<Uuid> {
    Uuid::from_slice(bytes).map_err(storage)
}

/// An outbox row as stored: the mutation, the change it waits for, its outcome, and when it was
/// made.
type RawEntry = (String, Option<Vec<u8>>, Option<String>, i64);

fn read_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawEntry> {
    Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
}

fn to_entry(raw: RawEntry) -> Result<Entry> {
    let (mutation, after, outcome, created_at) = raw;
    Ok(Entry {
        mutation: serde_json::from_str(&mutation).map_err(storage)?,
        after: after.as_deref().map(uuid_from).transpose()?,
        outcome: outcome
            .map(|o| serde_json::from_str(&o).map_err(storage))
            .transpose()?,
        created_at: OffsetDateTime::from_unix_timestamp_nanos(i128::from(created_at) * 1_000)
            .map_err(storage)?,
    })
}

/// Which of `uploading`, files still uploading or the places of held changes, `op` names in
/// its content at any depth (decision 0076).
pub(crate) fn waits_for(op: &Op, uploading: &HashSet<String>) -> Vec<String> {
    fn walk(value: &serde_json::Value, uploading: &HashSet<String>, found: &mut Vec<String>) {
        match value {
            serde_json::Value::String(s) if uploading.contains(s) && !found.contains(s) => {
                found.push(s.clone());
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(item, uploading, found);
                }
            }
            serde_json::Value::Object(fields) => {
                for item in fields.values() {
                    walk(item, uploading, found);
                }
            }
            _ => {}
        }
    }
    let mut found = Vec::new();
    if !uploading.is_empty()
        && let Some(content) = op.content()
    {
        walk(&content, uploading, &mut found);
    }
    found
}

/// The changes whose refusal is shown where the person made them: what they wrote, marked
/// "Not sent" (decision 0148).
const SHOWN_IN_PLACE: [(&str, &str); 3] = [
    (crate::chat::APP, "message.post"),
    (crate::mail::APP, "mail.send"),
    (crate::issues::APP, "issue.file"),
];

/// Whether a refusal of `op` is shown where it was made.
fn shown_in_place(op: &Op) -> bool {
    matches!(op, Op::Act { app, name, .. }
        if SHOWN_IN_PLACE.iter().any(|(a, n)| a == app && n == name))
}

fn micros_now() -> i64 {
    i64::try_from(OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000).unwrap_or(i64::MAX)
}

/// Moves what the outbox holds for `from` to `to`, and remembers it for what is queued for or
/// read by `from` later: the server answered a direct conversation chosen here with the one the
/// people already had (spec 8.2). Ids are `UUIDv7`s, so a change holds `from` only where it
/// names it.
fn move_ids(tx: &rusqlite::Transaction<'_>, from: ObjectId, to: ObjectId) -> Result<()> {
    tx.execute(
        "UPDATE outbox SET mutation = replace(mutation, ?1, ?2) WHERE instr(mutation, ?1) > 0",
        params![from.to_string(), to.to_string()],
    )
    .map_err(storage)?;
    let (from, to) = (*from.as_uuid().as_bytes(), *to.as_uuid().as_bytes());
    let ids = params![from, to];
    tx.execute("UPDATE outbox SET object = ?2 WHERE object = ?1", ids)
        .map_err(storage)?;
    tx.execute("UPDATE moved SET to_id = ?2 WHERE to_id = ?1", ids)
        .map_err(storage)?;
    tx.execute(
        "INSERT OR REPLACE INTO moved (from_id, to_id) VALUES (?1, ?2)",
        ids,
    )
    .map_err(storage)?;
    Ok(())
}

/// Every id that moved, with the id it became.
fn moves(conn: &rusqlite::Connection) -> Result<Vec<(ObjectId, ObjectId)>> {
    let mut statement = conn
        .prepare_cached("SELECT from_id, to_id FROM moved")
        .map_err(storage)?;
    let rows = statement
        .query_map([], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
        })
        .map_err(storage)?;
    let mut moves = Vec::new();
    for row in rows {
        let (from, to) = row.map_err(storage)?;
        moves.push((
            ObjectId::from_uuid(uuid_from(&from)?),
            ObjectId::from_uuid(uuid_from(&to)?),
        ));
    }
    Ok(moves)
}

/// `op`, naming each id that moved as the id it became.
fn follow_moves(conn: &rusqlite::Connection, op: Op) -> Result<Op> {
    let moves = moves(conn)?;
    if moves.is_empty() {
        return Ok(op);
    }
    let mut text = serde_json::to_string(&op).map_err(storage)?;
    for (from, to) in moves {
        text = text.replace(&from.to_string(), &to.to_string());
    }
    serde_json::from_str(&text).map_err(storage)
}

/// Drops the changes `replaces` matches that have no answer yet and that nothing waits on.
fn drop_pointless(tx: &rusqlite::Transaction<'_>, replaces: &impl Fn(&Op) -> bool) -> Result<()> {
    let mut statement = tx
        .prepare(
            "SELECT id, mutation FROM outbox o WHERE outcome IS NULL \
             AND NOT EXISTS (SELECT 1 FROM outbox w WHERE w.after = o.id)",
        )
        .map_err(storage)?;
    let unanswered = statement
        .query_map([], |r| {
            Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(storage)?;
    let mut pointless = Vec::new();
    for row in unanswered {
        let (id, earlier) = row.map_err(storage)?;
        let earlier: Mutation = serde_json::from_str(&earlier).map_err(storage)?;
        if replaces(&earlier.op) {
            pointless.push(id);
        }
    }
    for id in pointless {
        tx.execute("DELETE FROM outbox WHERE id = ?1", [id])
            .map_err(storage)?;
    }
    Ok(())
}

impl LocalStore {
    /// Writes `op` to the outbox as a new change, and returns its id.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn enqueue(&mut self, op: Op) -> Result<Uuid> {
        self.enqueue_replacing(op, |_| false)
    }

    /// Writes `op` to the outbox as [`LocalStore::enqueue`] does, first dropping the earlier
    /// changes it makes pointless: those `replaces` matches that have no answer yet and that
    /// nothing waits on, as a draft saved again replaces the save before it (decision 0056).
    /// One already on its way may still reach the server; the outbox sends a batch at a time,
    /// so this one follows it, and the server ends with this one.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn enqueue_replacing(&mut self, op: Op, replaces: impl Fn(&Op) -> bool) -> Result<Uuid> {
        let tx = write(&mut self.conn)?;
        let mutation = Mutation {
            id: Uuid::now_v7(),
            op: follow_moves(&tx, op)?,
        };
        let object = mutation.op.object();
        let annotating = mutation.op.is_annotation();
        drop_pointless(&tx, &replaces)?;
        // The latest change to the same object, not refused, that this one builds on, if any.
        // A change to the object builds on the last change to the object. A change to an
        // annotation builds on the last change to an annotation, or on the object's creation:
        // it does not move the object's version, so it must not take part in rebasing.
        let mut after: Option<Uuid> = None;
        {
            let mut statement = tx
                .prepare(
                    "SELECT id, mutation, outcome FROM outbox WHERE object = ?1 \
                     ORDER BY seq DESC",
                )
                .map_err(storage)?;
            let mut rows = statement
                .query([object.as_uuid().as_bytes()])
                .map_err(storage)?;
            while let Some(row) = rows.next().map_err(storage)? {
                let earlier: Mutation =
                    serde_json::from_str(&row.get::<_, String>(1).map_err(storage)?)
                        .map_err(storage)?;
                let builds_on = if annotating {
                    earlier.op.is_annotation() || matches!(earlier.op, Op::Create { .. })
                } else {
                    !earlier.op.is_annotation()
                };
                if !builds_on {
                    continue;
                }
                let outcome: Option<String> = row.get(2).map_err(storage)?;
                let refused = match outcome {
                    None => false,
                    Some(o) => !serde_json::from_str::<Outcome>(&o)
                        .map_err(storage)?
                        .is_committed(),
                };
                if !refused {
                    let id: Vec<u8> = row.get(0).map_err(storage)?;
                    after = Some(uuid_from(&id)?);
                    break;
                }
            }
        }
        // If that change has already committed, build on the version it made.
        let mut mutation = mutation;
        if let Some(previous) = after {
            let outcome: Option<String> = tx
                .query_row(
                    "SELECT outcome FROM outbox WHERE id = ?1",
                    [previous.as_bytes()],
                    |r| r.get(0),
                )
                .map_err(storage)?;
            match outcome
                .map(|o| serde_json::from_str::<Outcome>(&o).map_err(storage))
                .transpose()?
            {
                Some(Outcome::Committed { version, .. }) => {
                    mutation.op = mutation.op.rebased(version);
                    after = None;
                }
                // An action moves no version the outbox knows: only the order matters.
                Some(Outcome::Acted { .. }) => after = None,
                _ => {}
            }
        }
        tx.execute(
            "INSERT INTO outbox (id, object, mutation, after, outcome, created_at) \
             VALUES (?1, ?2, ?3, ?4, NULL, ?5)",
            params![
                mutation.id.as_bytes(),
                object.as_uuid().as_bytes(),
                serde_json::to_string(&mutation).map_err(storage)?,
                after.map(|a| *a.as_bytes()),
                micros_now(),
            ],
        )
        .map_err(storage)?;
        tx.commit().map_err(storage)?;
        Ok(mutation.id)
    }

    /// Every entry, oldest first.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn outbox(&self) -> Result<Vec<Entry>> {
        let mut statement = self
            .conn
            .prepare("SELECT mutation, after, outcome, created_at FROM outbox ORDER BY seq")
            .map_err(storage)?;
        let rows = statement.query_map([], read_entry).map_err(storage)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(to_entry(row.map_err(storage)?)?);
        }
        Ok(entries)
    }

    pub(crate) fn entry(&self, id: Uuid) -> Result<Option<Entry>> {
        self.conn
            .query_row(
                "SELECT mutation, after, outcome, created_at FROM outbox WHERE id = ?1",
                [id.as_bytes()],
                read_entry,
            )
            .optional()
            .map_err(storage)?
            .map(to_entry)
            .transpose()
    }

    /// The next batch to send: unanswered changes in order, each whose earlier change has
    /// committed, at most one per object, at most [`MAX_BATCH`].
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn next_batch(&self) -> Result<Vec<Mutation>> {
        let mut batch = Vec::new();
        let mut objects = HashSet::new();
        let uploading = self.files_uploading()?;
        let mut held_places: HashSet<String> = HashSet::new();
        for entry in self.outbox()? {
            if entry.outcome.is_some() {
                continue;
            }
            let object = entry.mutation.op.object();
            // A change that names a file still uploading waits for it, and so does every later
            // post in the same place, to keep their order (decision 0076). So does a later
            // change that names a held one's place in its content, such as a draft replying to
            // mail held for its file: sent first, the server would not know what it names.
            let places = entry.mutation.op.places();
            let held = places.iter().any(|p| held_places.contains(p))
                || !waits_for(&entry.mutation.op, &held_places).is_empty()
                || !waits_for(&entry.mutation.op, &uploading).is_empty();
            if held {
                held_places.extend(places);
                objects.insert(object);
                continue;
            }
            // Once one change to an object waits, later ones wait too.
            if entry.after.is_some() || !objects.insert(object) {
                objects.insert(object);
                continue;
            }
            batch.push(entry.mutation);
            if batch.len() == MAX_BATCH {
                break;
            }
        }
        Ok(batch)
    }

    /// Records the server's answer for change `id`. A commit rebases the changes waiting on
    /// it; a refusal refuses them too. Returns false if there is no such change (it was
    /// discarded meanwhile).
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn record_outcome(&mut self, id: Uuid, outcome: &Outcome) -> Result<bool> {
        let tx = write(&mut self.conn)?;
        let changed = tx
            .execute(
                "UPDATE outbox SET outcome = ?2 WHERE id = ?1 AND outcome IS NULL",
                params![
                    id.as_bytes(),
                    serde_json::to_string(outcome).map_err(storage)?
                ],
            )
            .map_err(storage)?;
        if changed == 0 {
            return Ok(false);
        }
        // A direct conversation the people already had: what waits for the one chosen here
        // goes to theirs (spec 8.2).
        if matches!(outcome, Outcome::Acted { data: Some(_), .. }) {
            let answered: String = tx
                .query_row(
                    "SELECT mutation FROM outbox WHERE id = ?1",
                    [id.as_bytes()],
                    |r| r.get(0),
                )
                .map_err(storage)?;
            let answered: Mutation = serde_json::from_str(&answered).map_err(storage)?;
            if let Some((from, to)) = crate::chat::opened_elsewhere(&answered.op, outcome) {
                move_ids(&tx, from, to)?;
            }
        }
        let mut waiting = vec![(id, outcome.clone())];
        while let Some((id, outcome)) = waiting.pop() {
            let mut dependents = Vec::new();
            {
                let mut statement = tx
                    .prepare("SELECT id, mutation FROM outbox WHERE after = ?1")
                    .map_err(storage)?;
                let rows = statement
                    .query_map([id.as_bytes()], |r| {
                        Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, String>(1)?))
                    })
                    .map_err(storage)?;
                for row in rows {
                    let (dependent, mutation) = row.map_err(storage)?;
                    dependents.push((
                        uuid_from(&dependent)?,
                        serde_json::from_str::<Mutation>(&mutation).map_err(storage)?,
                    ));
                }
            }
            for (dependent, mut mutation) in dependents {
                if outcome.is_committed() {
                    if let Outcome::Committed { version, .. } = outcome {
                        mutation.op = mutation.op.rebased(version);
                    }
                    tx.execute(
                        "UPDATE outbox SET mutation = ?2, after = NULL WHERE id = ?1",
                        params![
                            dependent.as_bytes(),
                            serde_json::to_string(&mutation).map_err(storage)?
                        ],
                    )
                    .map_err(storage)?;
                } else {
                    let blocked = Outcome::Blocked { by: id };
                    tx.execute(
                        "UPDATE outbox SET outcome = ?2, after = NULL WHERE id = ?1",
                        params![
                            dependent.as_bytes(),
                            serde_json::to_string(&blocked).map_err(storage)?
                        ],
                    )
                    .map_err(storage)?;
                    waiting.push((dependent, blocked));
                }
            }
        }
        tx.commit().map_err(storage)?;
        Ok(true)
    }

    /// The conversation `id` became, when the server answered it with one the people already
    /// had (spec 8.2); otherwise `id`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn moved_to(&self, id: ObjectId) -> Result<ObjectId> {
        let to: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT to_id FROM moved WHERE from_id = ?1",
                [id.as_uuid().as_bytes()],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage)?;
        to.map_or(Ok(id), |to| Ok(ObjectId::from_uuid(uuid_from(&to)?)))
    }

    /// Every conversation chosen here that became another, with the one it became.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn moved(&self) -> Result<Vec<(ObjectId, ObjectId)>> {
        moves(&self.conn)
    }

    /// Removes committed changes the cursor has reached: the store now holds the server's
    /// copy with them in. Returns how many were removed.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn finalise(&mut self) -> Result<usize> {
        self.finalised().map(|done| done.len())
    }

    /// Removes committed changes the cursor has reached, as [`LocalStore::finalise`] does,
    /// and returns them.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn finalised(&mut self) -> Result<Vec<Mutation>> {
        self.finalised_but_places_awaited(&HashSet::new())
    }

    /// Removes committed changes the cursor has reached, as [`LocalStore::finalised`] does,
    /// but keeps one that made a place the device does not yet hold, unless the place was
    /// refused: the cursor may pass the place being made before its snapshot comes, and until
    /// it does, the change is what shows it (decision 0184).
    ///
    /// # Errors
    /// If the database cannot be read or written.
    pub fn finalised_but_places_awaited(
        &mut self,
        refused: &HashSet<crate::store::Scope>,
    ) -> Result<Vec<Mutation>> {
        use crate::store::Scope;
        let cursor = self.cursor()?;
        let mut done = Vec::new();
        for entry in self.outbox()? {
            if let Some(seq) = entry.outcome.as_ref().and_then(Outcome::final_at)
                && seq <= cursor
            {
                if let Some(place) = entry.mutation.op.place_made()
                    && self.object(place)?.is_none()
                    && !refused.contains(&Scope::Container(place))
                    && !refused.contains(&Scope::Object(place))
                {
                    continue;
                }
                done.push(entry.mutation);
            }
        }
        for mutation in &done {
            self.conn
                .execute("DELETE FROM outbox WHERE id = ?1", [mutation.id.as_bytes()])
                .map_err(storage)?;
        }
        Ok(done)
    }

    /// Discards a refused change, or one waiting for a file it names to upload, which has
    /// never been sent (decision 0076). Other changes still pending cannot be discarded: one
    /// may already be on its way to the server.
    ///
    /// # Errors
    /// [`ClientError::NotAllowed`] if the change is not refused or waiting for a file, or does
    /// not exist.
    pub fn discard(&mut self, id: Uuid) -> Result<()> {
        let entry = self.entry(id)?;
        let unsent = entry.as_ref().is_some_and(|e| {
            e.outcome.is_none()
                && self
                    .files_uploading()
                    .is_ok_and(|up| !waits_for(&e.mutation.op, &up).is_empty())
        });
        match entry.and_then(|e| e.outcome) {
            None if unsent => {
                self.conn
                    .execute("DELETE FROM outbox WHERE id = ?1", [id.as_bytes()])
                    .map_err(storage)?;
                Ok(())
            }
            Some(outcome) if !outcome.is_committed() => {
                self.conn
                    .execute("DELETE FROM outbox WHERE id = ?1", [id.as_bytes()])
                    .map_err(storage)?;
                Ok(())
            }
            _ => Err(ClientError::NotAllowed(
                "only a refused change, or one waiting for a file, can be discarded".into(),
            )),
        }
    }

    /// Undoes the refused changes the person is not shown where they made them, and returns
    /// them. A refusal is shown only on what the person wrote: a message posted, mail sent and
    /// an issue filed keep theirs, marked "Not sent" in place, until the person sends it again
    /// or deletes it. Any other refused change, such as a read mark, a star or a move, and
    /// every change refused with it, is dropped, and the server's version shows again
    /// (decision 0148).
    ///
    /// A refused change was never sent on, so it names no file still uploading
    /// ([`Self::files_named`]); dropping it orphans nothing.
    ///
    /// # Errors
    /// If the database cannot be read or written.
    pub fn drop_unshown_refusals(&mut self) -> Result<Vec<Entry>> {
        let dropped: Vec<Entry> = self
            .outbox()?
            .into_iter()
            .filter(|e| {
                e.outcome.as_ref().is_some_and(|o| !o.is_committed())
                    && !shown_in_place(&e.mutation.op)
            })
            .collect();
        if dropped.is_empty() {
            return Ok(dropped);
        }
        let tx = write(&mut self.conn)?;
        for entry in &dropped {
            tx.execute(
                "DELETE FROM outbox WHERE id = ?1",
                [entry.mutation.id.as_bytes()],
            )
            .map_err(storage)?;
        }
        tx.commit().map_err(storage)?;
        Ok(dropped)
    }

    // -- What the UI sees ---------------------------------------------------------------

    /// The ids of the files this device is uploading to attach, which changes naming them
    /// wait for.
    pub(crate) fn files_uploading(&self) -> Result<HashSet<String>> {
        let mut statement = self
            .conn
            .prepare("SELECT new_file FROM uploads WHERE new_file IS NOT NULL")
            .map_err(storage)?;
        let rows = statement
            .query_map([], |r| r.get::<_, Vec<u8>>(0))
            .map_err(storage)?;
        let mut files = HashSet::new();
        for row in rows {
            files.insert(crate::store::id_from(&row.map_err(storage)?)?.to_string());
        }
        Ok(files)
    }

    /// The files still uploading that some change not yet answered names.
    pub(crate) fn files_named(&self) -> Result<HashSet<String>> {
        let uploading = self.files_uploading()?;
        let mut named = HashSet::new();
        for entry in self.outbox()? {
            if entry.outcome.is_none() {
                named.extend(waits_for(&entry.mutation.op, &uploading));
            }
        }
        Ok(named)
    }

    /// The outbox, for the UI.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn outbox_view(&self) -> Result<Vec<OutboxEntryView>> {
        let uploading = self.files_uploading()?;
        self.outbox()?
            .into_iter()
            .map(|entry| {
                let (status, refusal) = match &entry.outcome {
                    None => (OutboxStatus::Pending, None),
                    Some(Outcome::Committed { .. } | Outcome::Acted { .. }) => {
                        (OutboxStatus::Committed, None)
                    }
                    Some(other) => (OutboxStatus::Refused, Some(refusal(other))),
                };
                Ok(OutboxEntryView {
                    id: entry.mutation.id.to_string(),
                    object: entry.mutation.op.object().to_string(),
                    operation: entry.mutation.op.name().into(),
                    status,
                    refusal,
                    waiting_for: if entry.outcome.is_none() {
                        waits_for(&entry.mutation.op, &uploading)
                    } else {
                        Vec::new()
                    },
                    created_at: rfc3339(entry.created_at),
                })
            })
            .collect()
    }

    /// How many changes are pending (not yet final) and how many were refused.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn outbox_counts(&self) -> Result<(u64, u64)> {
        let (mut pending, mut refused) = (0, 0);
        for entry in self.outbox()? {
            match entry.outcome {
                None | Some(Outcome::Committed { .. } | Outcome::Acted { .. }) => pending += 1,
                Some(_) => refused += 1,
            }
        }
        Ok((pending, refused))
    }

    /// One object, with the user's changes that are not final shown on top.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn object_view(&self, id: ObjectId, user: PrincipalId) -> Result<Option<ObjectView>> {
        let overlay = self.overlay(user)?;
        if let Some(shown) = overlay.get(&id) {
            return Ok(shown.as_ref().map(to_view));
        }
        Ok(self.object(id)?.map(|o| to_view(&(o, false))))
    }

    /// The objects in `parent`, with the user's changes that are not final shown on top,
    /// oldest first. Trashed objects are left out unless `include_trashed`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn children_view(
        &self,
        parent: ObjectId,
        user: PrincipalId,
        include_trashed: bool,
    ) -> Result<Vec<ObjectView>> {
        let overlay = self.overlay(user)?;
        let mut shown: Vec<(Object, bool)> = Vec::new();
        for object in self.children(parent)? {
            if !overlay.contains_key(&object.id) {
                shown.push((object, false));
            }
        }
        for changed in overlay.into_values().flatten() {
            if changed.0.parent == Some(parent) {
                shown.push(changed);
            }
        }
        shown.retain(|(o, _)| include_trashed || o.state == State::Live);
        shown.sort_by_key(|a| (a.0.created_at, a.0.id));
        Ok(shown.iter().map(to_view).collect())
    }

    /// The annotations on `object` the user may see, with their changes that are not final
    /// shown on top, by kind, holder and key (decision 0028).
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn annotations_view(
        &self,
        object: ObjectId,
        user: PrincipalId,
    ) -> Result<Vec<AnnotationView>> {
        let held = self.annotations(object)?;
        let mut shown: Vec<AnnotationView> = held.iter().map(annotation_view).collect();
        for entry in self.outbox()? {
            if entry.mutation.op.object() != object || !entry.mutation.op.is_annotation() {
                continue;
            }
            let mut id = None;
            match &entry.outcome {
                None => {}
                Some(Outcome::Committed {
                    annotation: Some((annotation, version)),
                    ..
                }) => {
                    // Final once the store holds the server's copy with the change in.
                    let held = self.annotation_version(*annotation)?;
                    let applied = if *version == 0 {
                        held.is_none()
                    } else {
                        held.is_some_and(|v| v >= *version)
                    };
                    if applied {
                        continue;
                    }
                    id = Some(annotation.to_string());
                }
                // Nothing was there to clear, or it was refused.
                Some(_) => continue,
            }
            let own = |kind: &str| (!one_per_object(kind, &held)).then(|| user.to_string());
            match &entry.mutation.op {
                Op::Annotate {
                    kind, key, value, ..
                } => {
                    let holder = own(kind);
                    let set_at = rfc3339(entry.created_at);
                    if let Some(view) = shown
                        .iter_mut()
                        .find(|a| &a.kind == kind && a.holder == holder && &a.key == key)
                    {
                        view.value.clone_from(value);
                        view.set_at = set_at;
                        view.set_by = user.to_string();
                        view.pending = true;
                    } else {
                        shown.push(AnnotationView {
                            id,
                            kind: kind.clone(),
                            holder,
                            key: key.clone(),
                            value: value.clone(),
                            version: 0,
                            set_at,
                            set_by: user.to_string(),
                            pending: true,
                        });
                    }
                }
                Op::ClearAnnotation {
                    kind, key, holder, ..
                } => {
                    let holder = holder.map(|h| h.to_string()).or_else(|| own(kind));
                    shown.retain(|a| !(&a.kind == kind && a.holder == holder && &a.key == key));
                }
                _ => {}
            }
        }
        shown.sort_by(|a, b| (&a.kind, &a.holder, &a.key).cmp(&(&b.kind, &b.holder, &b.key)));
        Ok(shown)
    }

    /// Each object changed by an entry that is not final, as it would be with those changes:
    /// `(object, pending)`, or `None` if the object is not held and not created here.
    pub(crate) fn overlay(
        &self,
        user: PrincipalId,
    ) -> Result<HashMap<ObjectId, Option<(Object, bool)>>> {
        let mut shown: HashMap<ObjectId, Option<(Object, bool)>> = HashMap::new();
        for entry in self.outbox()? {
            // An action's effects are the app's to decide; the views that know the app show
            // what it is expected to do (decision 0054).
            if entry.mutation.op.is_annotation() || entry.mutation.op.is_action() {
                continue;
            }
            match &entry.outcome {
                None => {}
                Some(Outcome::Committed { version, .. }) => {
                    // Already in the server's copy the store holds.
                    let held = self.object(entry.mutation.op.object())?;
                    if held.is_some_and(|o| o.version >= *version) {
                        continue;
                    }
                }
                Some(_) => continue,
            }
            let id = entry.mutation.op.object();
            let current = match shown.remove(&id) {
                Some(current) => current.map(|(o, _)| o),
                None => self.object(id)?,
            };
            let next =
                self.apply_op(current, &entry.mutation.op, user, entry.created_at, &shown)?;
            shown.insert(id, next.map(|o| (o, true)));
        }
        Ok(shown)
    }

    fn apply_op(
        &self,
        current: Option<Object>,
        op: &Op,
        user: PrincipalId,
        at: OffsetDateTime,
        shown: &HashMap<ObjectId, Option<(Object, bool)>>,
    ) -> Result<Option<Object>> {
        if let Op::Create {
            object,
            type_name,
            parent,
            body,
            owner,
            inherits,
            classification,
            retention_class,
        } = op
        {
            let parent_object = match shown.get(parent) {
                Some(p) => p.as_ref().map(|(o, _)| o.clone()),
                None => self.object(*parent)?,
            };
            let mut path = parent_object.map(|p| p.path).unwrap_or_default();
            path.push(*parent);
            let org = self
                .account()?
                .map(|a| a.org)
                .ok_or_else(|| ClientError::Storage("no account".into()))?;
            return Ok(Some(Object {
                id: *object,
                org,
                type_ref: scribant_model::names::TypeRef {
                    name: type_name
                        .parse()
                        .map_err(|_| ClientError::Storage(format!("bad type {type_name}")))?,
                    version: 0,
                },
                parent: Some(*parent),
                path,
                version: 0,
                created_at: at,
                created_by: user,
                modified_at: at,
                modified_by: user,
                owner: owner.unwrap_or(user),
                inherits: *inherits,
                inherits_capped: false,
                retention_class: retention_class.clone(),
                classification: classification.clone(),
                state: State::Live,
                trash: None,
                lifecycle_state: None,
                legal_hold: false,
                body: body.clone(),
            }));
        }
        let Some(mut object) = current else {
            return Ok(None);
        };
        object.modified_at = at;
        object.modified_by = user;
        match op {
            Op::Update { patch, .. } => {
                if let serde_json::Value::Object(body) = &mut object.body {
                    for (field, value) in patch {
                        if value.is_null() {
                            body.remove(field);
                        } else {
                            body.insert(field.clone(), value.clone());
                        }
                    }
                }
            }
            Op::Move { parent, .. } => {
                let parent_object = match shown.get(parent) {
                    Some(p) => p.as_ref().map(|(o, _)| o.clone()),
                    None => self.object(*parent)?,
                };
                let mut path = parent_object.map(|p| p.path).unwrap_or_default();
                path.push(*parent);
                object.parent = Some(*parent);
                object.path = path;
            }
            Op::Trash { .. } => object.state = State::Trashed,
            Op::Restore { .. } => object.state = State::Live,
            Op::Transition { to, .. } => object.lifecycle_state = Some(to.clone()),
            Op::SetInherits {
                inherits, capped, ..
            } => {
                object.inherits = *inherits;
                object.inherits_capped = *capped;
            }
            Op::TransferOwner { owner, .. } => object.owner = *owner,
            Op::Create { .. }
            | Op::Grant { .. }
            | Op::Revoke { .. }
            | Op::Annotate { .. }
            | Op::ClearAnnotation { .. }
            | Op::Act { .. } => {}
        }
        Ok(Some(object))
    }
}

/// Whether `kind` has one annotation per object rather than one per person, for showing a
/// change not yet final. An annotation of the kind already held answers it; then the built-in
/// kinds; otherwise it is per person, the default (decision 0028). The server's copy replaces
/// what is shown once the change is final.
fn one_per_object(kind: &str, held: &[Annotation]) -> bool {
    static BUILTINS: LazyLock<Option<TypeRegistry>> =
        LazyLock::new(|| TypeRegistry::with_builtins().ok());
    if let Some(a) = held.iter().find(|a| a.kind.as_str() == kind) {
        return a.holder.is_none();
    }
    kind.parse::<TypeName>()
        .ok()
        .and_then(|name| Some(BUILTINS.as_ref()?.kind(&name)?.per == Per::Object))
        .unwrap_or(false)
}

fn annotation_view(a: &Annotation) -> AnnotationView {
    AnnotationView {
        id: Some(a.id.to_string()),
        kind: a.kind.as_str().to_owned(),
        holder: a.holder.map(|h| h.to_string()),
        key: a.key.clone(),
        value: a.value.clone(),
        version: a.version,
        set_at: rfc3339(a.set_at),
        set_by: a.set_by.to_string(),
        pending: false,
    }
}

pub(crate) fn rfc3339(at: OffsetDateTime) -> String {
    at.format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}

pub(crate) fn to_view((object, pending): &(Object, bool)) -> ObjectView {
    ObjectView {
        id: object.id.to_string(),
        type_name: object.type_ref.name.as_str().to_owned(),
        parent: object.parent.map(|p| p.to_string()),
        version: object.version,
        state: if object.state == State::Live {
            ObjectState::Live
        } else {
            ObjectState::Trashed
        },
        body: object.body.clone(),
        created_at: rfc3339(object.created_at),
        modified_at: rfc3339(object.modified_at),
        inherits: object.inherits,
        inherits_capped: object.inherits_capped,
        pending: *pending,
    }
}

pub(crate) fn refusal(outcome: &Outcome) -> Refusal {
    match outcome {
        Outcome::Conflict { current } => Refusal::Conflict {
            current: current.as_ref().map(|o| to_view(&((**o).clone(), false))),
        },
        Outcome::Denied { verb } => Refusal::Denied { verb: verb.clone() },
        Outcome::Invalid { errors } => Refusal::Invalid {
            errors: errors.clone(),
        },
        Outcome::Refused { reason } => Refusal::Refused {
            reason: reason.clone(),
        },
        Outcome::NotFound | Outcome::Committed { .. } | Outcome::Acted { .. } => Refusal::NotFound,
        Outcome::Blocked { by } => Refusal::Blocked { by: by.to_string() },
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use scribant_model::{DeviceId, OrgId};

    use super::*;
    use crate::secrets::Secret;
    use crate::store::AccountRecord;

    fn store() -> (LocalStore, PrincipalId, ObjectId) {
        let folder = std::env::temp_dir().join(format!("scribant-outbox-test-{}", Uuid::now_v7()));
        let store = LocalStore::open(&folder, &Secret::random().unwrap()).unwrap();
        let user = PrincipalId::from_uuid(Uuid::now_v7());
        store
            .set_account(&AccountRecord {
                org: OrgId::from_uuid(Uuid::now_v7()),
                org_name: "Acme".into(),
                host: "acme.example".into(),
                port: 443,
                connect_to: None,
                extra_roots: Vec::new(),
                org_key: Vec::new(),
                device: DeviceId::from_uuid(Uuid::now_v7()),
                user,
                user_name: String::new(),
                pending: false,
            })
            .unwrap();
        (store, user, ObjectId::from_uuid(Uuid::now_v7()))
    }

    fn create(object: ObjectId, parent: ObjectId, name: &str) -> Op {
        Op::Create {
            object,
            type_name: "coldline.space".into(),
            parent,
            body: serde_json::json!({ "name": name }),
            owner: None,
            inherits: true,
            classification: None,
            retention_class: None,
        }
    }

    fn rename(object: ObjectId, base: u64, name: &str) -> Op {
        let mut patch = serde_json::Map::new();
        patch.insert("name".into(), name.into());
        Op::Update {
            object,
            base,
            patch,
        }
    }

    fn committed(version: u64, seq: u64) -> Outcome {
        Outcome::Committed {
            version,
            seq,
            grant: None,
            annotation: None,
        }
    }

    #[test]
    fn a_change_naming_mail_held_for_its_file_waits_for_it() {
        let (mut store, _, _) = store();
        let (container, file) = (ObjectId::generate(), ObjectId::generate());
        let mail = ObjectId::generate();
        store
            .conn
            .execute(
                "INSERT INTO uploads (id, source, source_size, source_mtime, name, media_type, \
                 sha256, new_file, sent, state, created_at) \
                 VALUES (?1, '', 3, 0, 'Planner.pdf', 'application/pdf', ?2, ?3, 0, 'waiting', 0)",
                rusqlite::params![
                    Uuid::now_v7().as_bytes().to_vec(),
                    vec![0u8; 32],
                    file.as_uuid().as_bytes().to_vec()
                ],
            )
            .unwrap();
        let act = |object: ObjectId, name: &str, input: serde_json::Value| Op::Act {
            object,
            app: "coldline.mail".into(),
            name: name.into(),
            target: None,
            input,
        };
        // The mail waits for its file.
        store
            .enqueue(act(
                mail,
                "mail.send",
                serde_json::json!({ "id": mail.to_string(), "attachments": [file.to_string()] }),
            ))
            .unwrap();
        // A reply's draft names the mail, so it waits too.
        let reply = ObjectId::generate();
        store
            .enqueue(act(
                container,
                "draft.save",
                serde_json::json!({ "id": reply.to_string(), "reply_to": mail.to_string() }),
            ))
            .unwrap();
        // Marking other mail read is not held up.
        let other = ObjectId::generate();
        store
            .enqueue(act(
                other,
                "mail.read",
                serde_json::json!({ "id": other.to_string() }),
            ))
            .unwrap();
        let sent: Vec<String> = store
            .next_batch()
            .unwrap()
            .iter()
            .map(|m| m.op.content().unwrap()["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(sent, vec![other.to_string()]);
        // Once the file is up, the mail goes, and the reply after it.
        store.conn.execute("DELETE FROM uploads", []).unwrap();
        let sent: Vec<String> = store
            .next_batch()
            .unwrap()
            .iter()
            .map(|m| m.op.content().unwrap()["id"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            sent,
            vec![mail.to_string(), reply.to_string(), other.to_string()]
        );
    }

    #[test]
    fn a_change_waits_for_each_uploading_file_its_content_names() {
        let (file, image, done) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
        let channel = ObjectId::from_uuid(Uuid::now_v7());
        let post = Op::Act {
            object: ObjectId::from_uuid(Uuid::now_v7()),
            app: "coldline.chat".into(),
            name: "message.post".into(),
            target: Some(channel),
            input: serde_json::json!({
                "conversation": channel.to_string(),
                "attachments": [file.to_string(), done.to_string()],
                "body": { "type": "doc", "content": [{ "type": "paragraph", "content": [
                    { "type": "image", "attrs": { "file": image.to_string() } },
                    { "type": "image", "attrs": { "file": image.to_string() } },
                ] }] },
            }),
        };
        let uploading: HashSet<String> = [file, image].iter().map(ToString::to_string).collect();
        // Both, once each, wherever they are named; not the file already uploaded.
        let mut waits = waits_for(&post, &uploading);
        waits.sort();
        let mut expected = vec![file.to_string(), image.to_string()];
        expected.sort();
        assert_eq!(waits, expected);
        // Nothing uploading, nothing to wait for.
        assert!(waits_for(&post, &HashSet::new()).is_empty());
        // What waits behind it: changes about the message, or in its conversation.
        assert_eq!(
            post.places(),
            vec![post.object().to_string(), channel.to_string()]
        );
    }

    #[test]
    fn a_new_object_shows_at_once_as_pending() {
        let (mut store, user, root) = store();
        let space = ObjectId::from_uuid(Uuid::now_v7());
        store.enqueue(create(space, root, "Design")).unwrap();
        let shown = store.children_view(root, user, false).unwrap();
        assert_eq!(shown.len(), 1);
        assert!(shown[0].pending);
        assert_eq!(shown[0].body["name"], "Design");
        assert_eq!(shown[0].version, 0);
    }

    #[test]
    fn changes_to_one_object_go_one_at_a_time_and_rebase() {
        let (mut store, user, root) = store();
        let space = ObjectId::from_uuid(Uuid::now_v7());
        let first = store.enqueue(create(space, root, "Design")).unwrap();
        let second = store.enqueue(rename(space, 0, "Design team")).unwrap();
        let third = store.enqueue(rename(space, 0, "Design guild")).unwrap();
        // Only the create goes in the first batch.
        let batch = store.next_batch().unwrap();
        assert_eq!(batch.iter().map(|m| m.id).collect::<Vec<_>>(), vec![first]);
        // The UI shows all three applied.
        assert_eq!(
            store.object_view(space, user).unwrap().unwrap().body["name"],
            "Design guild"
        );
        // The create commits as version 1: the first rename is rebased onto it and goes next.
        assert!(store.record_outcome(first, &committed(1, 10)).unwrap());
        let batch = store.next_batch().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].id, second);
        assert_eq!(batch[0].op.base(), Some(1));
        store.record_outcome(second, &committed(2, 11)).unwrap();
        let batch = store.next_batch().unwrap();
        assert_eq!(batch[0].id, third);
        assert_eq!(batch[0].op.base(), Some(2));
    }

    #[test]
    fn a_refusal_blocks_what_was_built_on_it() {
        let (mut store, user, root) = store();
        let space = ObjectId::from_uuid(Uuid::now_v7());
        let first = store.enqueue(create(space, root, "Design")).unwrap();
        let second = store.enqueue(rename(space, 0, "Design team")).unwrap();
        store
            .record_outcome(
                first,
                &Outcome::Denied {
                    verb: "create_child".into(),
                },
            )
            .unwrap();
        let entries = store.outbox().unwrap();
        assert_eq!(entries[1].outcome, Some(Outcome::Blocked { by: first }));
        assert!(store.next_batch().unwrap().is_empty());
        // Rolled back: nothing is shown.
        assert!(store.children_view(root, user, true).unwrap().is_empty());
        assert_eq!(store.outbox_counts().unwrap(), (0, 2));
        // Pending changes cannot be discarded; refused ones can.
        store.discard(second).unwrap();
        store.discard(first).unwrap();
        assert!(store.outbox().unwrap().is_empty());
    }

    #[test]
    fn independent_objects_share_a_batch_and_committed_changes_finalise() {
        let (mut store, _, root) = store();
        let a = ObjectId::from_uuid(Uuid::now_v7());
        let b = ObjectId::from_uuid(Uuid::now_v7());
        let first = store.enqueue(create(a, root, "A")).unwrap();
        let second = store.enqueue(create(b, root, "B")).unwrap();
        assert_eq!(store.next_batch().unwrap().len(), 2);
        assert!(store.discard(first).is_err());
        store.record_outcome(first, &committed(1, 10)).unwrap();
        store.record_outcome(second, &committed(1, 11)).unwrap();
        // Recorded once only.
        assert!(!store.record_outcome(second, &committed(1, 11)).unwrap());
        // Each space made here finalises once the device holds it.
        store
            .apply_events(&[crate::store::tests::object(a, &[root], 1)], &[], 10)
            .unwrap();
        assert_eq!(store.finalise().unwrap(), 1);
        store
            .apply_events(&[crate::store::tests::object(b, &[root], 1)], &[], 11)
            .unwrap();
        assert_eq!(store.finalise().unwrap(), 1);
        assert!(store.outbox().unwrap().is_empty());
    }

    /// The cursor may pass a place being made before its snapshot comes: until the device holds
    /// it, or it is refused, the change stays, and shows it (decision 0184).
    #[test]
    fn a_place_made_here_stays_in_the_outbox_until_the_device_holds_it() {
        let (mut store, user, root) = store();
        let space = ObjectId::from_uuid(Uuid::now_v7());
        let made = store.enqueue(create(space, root, "Roadmap")).unwrap();
        store.record_outcome(made, &committed(1, 10)).unwrap();
        store.advance_cursor(12).unwrap();
        assert_eq!(store.finalise().unwrap(), 0);
        assert!(store.object_view(space, user).unwrap().is_some());

        // Refused, it goes, as nothing more will come.
        let refused = HashSet::from([crate::store::Scope::Container(space)]);
        assert_eq!(
            store.finalised_but_places_awaited(&refused).unwrap().len(),
            1
        );

        // Held, it goes too, and the server's copy shows.
        let other = ObjectId::from_uuid(Uuid::now_v7());
        let made = store.enqueue(create(other, root, "Plans")).unwrap();
        store.record_outcome(made, &committed(1, 13)).unwrap();
        store.advance_cursor(13).unwrap();
        assert_eq!(store.finalise().unwrap(), 0);
        store
            .begin_resync(
                crate::store::Scope::Container(other),
                &[crate::store::tests::object(other, &[root], 1)],
                &[],
            )
            .unwrap();
        assert_eq!(store.finalise().unwrap(), 1);
        assert!(store.object_view(other, user).unwrap().is_some());
    }

    #[test]
    fn only_what_the_person_wrote_keeps_its_refusal() {
        let (mut store, user, root) = store();
        let act = |app: &str, name: &str| Op::Act {
            object: ObjectId::generate(),
            app: app.into(),
            name: name.into(),
            target: None,
            input: serde_json::json!({}),
        };
        let mut kept = Vec::new();
        for (app, name) in SHOWN_IN_PLACE {
            kept.push(store.enqueue(act(app, name)).unwrap());
        }
        let read = store.enqueue(act(crate::mail::APP, "mail.read")).unwrap();
        // A rename that conflicts, and a change built on a refused create.
        let space = ObjectId::from_uuid(Uuid::now_v7());
        let mut current = crate::store::tests::object(space, &[root], 7);
        current.body = serde_json::json!({ "name": "Theirs" });
        store
            .apply_objects(std::slice::from_ref(&current), &[])
            .unwrap();
        let mine = store.enqueue(rename(space, 6, "Mine")).unwrap();
        let other = ObjectId::from_uuid(Uuid::now_v7());
        let created = store.enqueue(create(other, root, "Design")).unwrap();
        store.enqueue(react(other, "x")).unwrap();
        let denied = Outcome::Denied { verb: "act".into() };
        for id in kept.iter().chain([&read, &created]) {
            store.record_outcome(*id, &denied).unwrap();
        }
        store
            .record_outcome(
                mine,
                &Outcome::Conflict {
                    current: Some(Box::new(current)),
                },
            )
            .unwrap();
        assert_eq!(store.outbox_counts().unwrap(), (0, 7));

        let dropped = store.drop_unshown_refusals().unwrap();
        assert_eq!(dropped.len(), 4);
        let left: Vec<Uuid> = store
            .outbox()
            .unwrap()
            .iter()
            .map(|e| e.mutation.id)
            .collect();
        assert_eq!(left, kept);
        // The server's version shows again.
        let shown = store.object_view(space, user).unwrap().unwrap();
        assert_eq!(shown.body["name"], "Theirs");
        // Nothing more to drop.
        assert!(store.drop_unshown_refusals().unwrap().is_empty());
    }

    fn annotation(
        object: ObjectId,
        kind: &str,
        holder: Option<PrincipalId>,
        key: &str,
        version: u64,
    ) -> Annotation {
        Annotation {
            id: scribant_model::AnnotationId::generate(),
            object,
            kind: kind.parse().unwrap(),
            holder,
            key: key.into(),
            shared: kind != "test.saved",
            value: serde_json::json!({}),
            version,
            set_at: OffsetDateTime::now_utc(),
            set_by: holder.unwrap_or_else(|| PrincipalId::from_uuid(Uuid::now_v7())),
        }
    }

    fn react(object: ObjectId, key: &str) -> Op {
        Op::Annotate {
            object,
            kind: "test.reaction".into(),
            key: key.into(),
            value: serde_json::json!({}),
        }
    }

    #[test]
    fn annotations_wait_for_the_create_but_never_rebase_the_object() {
        let (mut store, _, root) = store();
        let space = ObjectId::from_uuid(Uuid::now_v7());
        let first = store.enqueue(create(space, root, "Design")).unwrap();
        let reaction = store.enqueue(react(space, "+1")).unwrap();
        let rename = store.enqueue(rename(space, 0, "Design team")).unwrap();
        let entries = store.outbox().unwrap();
        assert_eq!(entries[1].after, Some(first));
        // The rename builds on the create, not on the reaction.
        assert_eq!(entries[2].after, Some(first));
        assert_eq!(
            store
                .next_batch()
                .unwrap()
                .iter()
                .map(|m| m.id)
                .collect::<Vec<_>>(),
            vec![first]
        );
        store.record_outcome(first, &committed(1, 10)).unwrap();
        // One change per object per batch: the reaction goes first, then the rename.
        assert_eq!(
            store
                .next_batch()
                .unwrap()
                .iter()
                .map(|m| m.id)
                .collect::<Vec<_>>(),
            vec![reaction]
        );
        // Someone else has meanwhile moved the object to version 5. The reaction's commit
        // reports it, but the rename must still be based on the version the user saw, so that
        // it conflicts rather than overwriting their change.
        let set = scribant_model::AnnotationId::generate();
        store
            .record_outcome(
                reaction,
                &Outcome::Committed {
                    version: 5,
                    seq: 12,
                    grant: None,
                    annotation: Some((set, 1)),
                },
            )
            .unwrap();
        let batch = store.next_batch().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].id, rename);
        assert_eq!(batch[0].op.base(), Some(1));
        // An annotation change made after the reaction committed waits for nothing.
        store.enqueue(react(space, "tada")).unwrap();
        assert_eq!(store.outbox().unwrap()[3].after, None);
    }

    #[test]
    fn pending_annotations_show_on_top_until_final() {
        let (mut store, user, root) = store();
        let space = ObjectId::from_uuid(Uuid::now_v7());
        let ben = PrincipalId::from_uuid(Uuid::now_v7());
        let bens = annotation(space, "test.reaction", Some(ben), "+1", 1);
        let saved = annotation(space, "test.saved", Some(user), "", 2);
        store
            .apply_objects(
                &[crate::store::tests::object(space, &[root], 1)],
                &[bens.clone(), saved.clone()],
            )
            .unwrap();
        let shown = store.annotations_view(space, user).unwrap();
        assert_eq!(shown.len(), 2);
        assert!(shown.iter().all(|a| !a.pending));

        // The user reacts and unsaves: both show at once.
        let mine = store.enqueue(react(space, "+1")).unwrap();
        let unsave = store
            .enqueue(Op::ClearAnnotation {
                object: space,
                kind: "test.saved".into(),
                key: String::new(),
                holder: None,
            })
            .unwrap();
        let shown = store.annotations_view(space, user).unwrap();
        assert_eq!(shown.len(), 2);
        let new = shown
            .iter()
            .find(|a| a.holder == Some(user.to_string()))
            .unwrap();
        assert_eq!(
            (new.kind.as_str(), new.key.as_str()),
            ("test.reaction", "+1")
        );
        assert!(new.pending && new.id.is_none() && new.version == 0);
        assert!(shown.iter().all(|a| a.kind != "test.saved"));

        // Committed but not yet final: still shown, now with its id.
        let id = scribant_model::AnnotationId::generate();
        store
            .record_outcome(
                mine,
                &Outcome::Committed {
                    version: 1,
                    seq: 12,
                    grant: None,
                    annotation: Some((id, 1)),
                },
            )
            .unwrap();
        store
            .record_outcome(
                unsave,
                &Outcome::Committed {
                    version: 1,
                    seq: 13,
                    grant: None,
                    annotation: Some((saved.id, 0)),
                },
            )
            .unwrap();
        let shown = store.annotations_view(space, user).unwrap();
        let new = shown
            .iter()
            .find(|a| a.holder == Some(user.to_string()))
            .unwrap();
        assert!(new.pending);
        assert_eq!(new.id, Some(id.to_string()));
        assert!(shown.iter().all(|a| a.kind != "test.saved"));

        // The server's copies arrive: shown as held, not pending.
        let mut set = annotation(space, "test.reaction", Some(user), "+1", 1);
        set.id = id;
        store
            .apply_events(
                &[],
                &[
                    crate::store::AnnotationUpdate::Set(set),
                    crate::store::AnnotationUpdate::Cleared(saved.id),
                ],
                13,
            )
            .unwrap();
        let shown = store.annotations_view(space, user).unwrap();
        assert_eq!(shown.len(), 2);
        assert!(shown.iter().all(|a| !a.pending));
        assert_eq!(store.finalise().unwrap(), 2);

        // A refused change is not shown.
        let refused = store.enqueue(react(space, "tada")).unwrap();
        store
            .record_outcome(
                refused,
                &Outcome::Denied {
                    verb: "comment".into(),
                },
            )
            .unwrap();
        assert_eq!(store.annotations_view(space, user).unwrap().len(), 2);
        // Nor does an annotation change mark the object as pending.
        store.enqueue(react(space, "eyes")).unwrap();
        assert!(!store.object_view(space, user).unwrap().unwrap().pending);
    }
}
