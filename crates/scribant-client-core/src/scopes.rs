//! What a device keeps (spec 5.6, decision 0184): not the org's root, but the scopes its
//! screens need, so that it holds what its user works with rather than everything they can see.
//!
//! - The `own` scope: each of the user's own marks, with the object it is on.
//! - The Direct container, so their direct conversations; the Mail container; and the org's
//!   Attachments container, where the files attached to messages and mail are.
//! - Each channel they have joined, and each private channel they were added to (decision
//!   0062).
//! - Each issue list they can view.
//! - Each folder they starred.
//! - What they opened, while it is among the [`RECENT`] most recently opened.
//!
//! The directory names everything else, so that a screen can show a channel to join or a
//! folder never opened by name until its scope is held.

use std::collections::{HashMap, HashSet};

use rusqlite::params;
use scribant_model::{ObjectId, PrincipalId, builtin};
use time::OffsetDateTime;

use crate::error::Result;
use crate::store::{
    LocalStore, Scope, account_user, id_bytes, scope_key, scopes_from, storage, write,
};

/// How many of what the user opened the device keeps.
pub const RECENT: usize = 20;

impl LocalStore {
    /// The scopes the device keeps for `user`, the org's Attachments container being
    /// `attachments` (decision 0184).
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn wanted_scopes(
        &self,
        user: PrincipalId,
        attachments: Option<ObjectId>,
    ) -> Result<HashSet<Scope>> {
        let mut wanted = HashSet::from([Scope::Own]);
        wanted.extend(attachments.map(Scope::Container));
        let navigation = self.directory()?.map(|d| d.navigation).unwrap_or_default();
        let mut types: HashMap<ObjectId, &str> = HashMap::new();
        for entry in &navigation {
            let Ok(id) = entry.id.parse::<ObjectId>() else {
                continue;
            };
            types.insert(id, entry.type_name.as_str());
            let name = entry.type_name.as_str();
            let kept = name == builtin::direct_container().as_str()
                || name == builtin::mail_container().as_str()
                || name == builtin::issue_list().as_str()
                // Added to a private channel is joined (decision 0062): seeing one is being in it.
                || (name == builtin::chat_channel().as_str()
                    && entry.kind.as_deref() == Some("private"));
            if kept {
                wanted.insert(Scope::Container(id));
            }
        }
        for joined in self.annotations_of_kind(builtin::chat_membership().as_str())? {
            if joined.holder == Some(user) {
                wanted.insert(Scope::Container(joined.object));
            }
        }
        for starred in self.annotations_of_kind(builtin::docs_starred().as_str())? {
            if starred.holder == Some(user)
                && types.get(&starred.object) == Some(&builtin::folder().as_str())
            {
                wanted.insert(Scope::Container(starred.object));
            }
        }
        wanted.extend(self.recent_scopes()?);
        Ok(wanted)
    }

    /// The objects this device does not hold that a change of its own, not yet answered, names:
    /// the server may not have made them yet.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn unmade(&self) -> Result<HashSet<ObjectId>> {
        let mut unmade = HashSet::new();
        for entry in self.outbox()? {
            let object = entry.mutation.op.object();
            if entry.outcome.is_none() && self.object(object)?.is_none() {
                unmade.insert(object);
            }
        }
        Ok(unmade)
    }

    /// Remembers that the user opened what `scope` holds, at `at`, keeping the [`RECENT`]
    /// most recent. Returns whether it was not among them before.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn opened_scope(&mut self, scope: Scope, at: OffsetDateTime) -> Result<bool> {
        let tx = write(&mut self.conn)?;
        let key = scope_key(scope)?;
        let was: bool = tx
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM opened WHERE scope = ?1)",
                [&key],
                |r| r.get(0),
            )
            .map_err(storage)?;
        let at = i64::try_from(at.unix_timestamp_nanos()).unwrap_or(i64::MAX);
        tx.execute(
            "INSERT INTO opened (scope, at) VALUES (?1, ?2) \
             ON CONFLICT (scope) DO UPDATE SET at = excluded.at",
            params![key, at],
        )
        .map_err(storage)?;
        tx.execute(
            "DELETE FROM opened WHERE scope NOT IN \
             (SELECT scope FROM opened ORDER BY at DESC, scope LIMIT ?1)",
            [i64::try_from(RECENT).unwrap_or(i64::MAX)],
        )
        .map_err(storage)?;
        tx.commit().map_err(storage)?;
        Ok(!was)
    }

    /// Forgets that the user opened what `scope` holds: the server refused it.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn forget_opened(&mut self, scope: Scope) -> Result<()> {
        self.conn
            .execute("DELETE FROM opened WHERE scope = ?1", [scope_key(scope)?])
            .map_err(storage)?;
        Ok(())
    }

    /// The scopes of what the user opened most recently, newest first.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn recent_scopes(&self) -> Result<Vec<Scope>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT scope FROM opened ORDER BY at DESC, scope LIMIT ?1")
            .map_err(storage)?;
        let keys = statement
            .query_map([i64::try_from(RECENT).unwrap_or(i64::MAX)], |r| {
                r.get::<_, String>(0)
            })
            .map_err(storage)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(storage)?;
        scopes_from(keys)
    }

    /// Moves a device that held the org's root over to `scopes` (decision 0184): they are
    /// held from now on, since the root held all of them, but for the own scope, whose
    /// snapshot the server sends; and what lies in none of them, and is not one of the user's
    /// own marks, is deleted. Returns how many objects were deleted.
    ///
    /// The file is then rewritten to the size of what is left: SQLite keeps the pages it
    /// freed for later writes, so a device that held the whole org would go on taking the
    /// disk it took before. That it cannot be rewritten, as when another process is reading
    /// a page at that moment, is logged and the move stands.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn move_to_scopes(&mut self, scopes: &HashSet<Scope>) -> Result<usize> {
        let tx = write(&mut self.conn)?;
        tx.execute("DELETE FROM scopes", []).map_err(storage)?;
        tx.execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS keep_containers (id BLOB PRIMARY KEY) WITHOUT ROWID;
             CREATE TEMP TABLE IF NOT EXISTS keep_objects (id BLOB PRIMARY KEY) WITHOUT ROWID;
             DELETE FROM temp.keep_containers;
             DELETE FROM temp.keep_objects;",
        )
        .map_err(storage)?;
        for scope in scopes {
            let table = match scope {
                Scope::Own => continue,
                Scope::Container(id) => ("keep_containers", *id),
                Scope::Object(id) => ("keep_objects", *id),
            };
            tx.execute(
                "INSERT INTO scopes (scope) VALUES (?1) ON CONFLICT DO NOTHING",
                [scope_key(*scope)?],
            )
            .map_err(storage)?;
            tx.execute(
                &format!(
                    "INSERT INTO temp.{} (id) VALUES (?1) ON CONFLICT DO NOTHING",
                    table.0
                ),
                [id_bytes(table.1)],
            )
            .map_err(storage)?;
        }
        let user = account_user(&tx)?;
        let deleted = tx
            .execute(
                "DELETE FROM objects WHERE id NOT IN (SELECT id FROM temp.keep_containers) \
                 AND id NOT IN (SELECT id FROM temp.keep_objects) \
                 AND NOT EXISTS (SELECT 1 FROM ancestors a WHERE a.object = objects.id \
                 AND a.ancestor IN (SELECT id FROM temp.keep_containers)) \
                 AND NOT EXISTS (SELECT 1 FROM annotations n WHERE n.object = objects.id \
                 AND n.holder = ?1)",
                [user.as_uuid().as_bytes()],
            )
            .map_err(storage)?;
        tx.execute_batch("DELETE FROM temp.keep_containers; DELETE FROM temp.keep_objects;")
            .map_err(storage)?;
        tx.commit().map_err(storage)?;
        if deleted > 0 {
            self.compact();
        }
        Ok(deleted)
    }
}

#[cfg(test)]
mod tests {
    use scribant_model::{DeviceId, OrgId};
    use uuid::Uuid;

    use super::*;
    use crate::secrets::Secret;
    use crate::store::AccountRecord;
    use crate::store::tests::{object, temp_folder};

    fn pragma(store: &LocalStore, name: &str) -> i64 {
        store
            .conn
            .query_row(&format!("PRAGMA {name}"), [], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn moving_over_keeps_the_scopes_deletes_the_rest_and_gives_back_the_disk() {
        let folder = temp_folder();
        let mut store = LocalStore::open(&folder, &Secret::random().unwrap()).unwrap();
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
                user: PrincipalId::from_uuid(Uuid::now_v7()),
                user_name: String::new(),
                pending: false,
            })
            .unwrap();
        let id = || ObjectId::from_uuid(Uuid::now_v7());
        let (root, kept, kept_child, single, gone) = (id(), id(), id(), id(), id());
        // The root held two spaces and, under the one not kept, a great deal.
        let mut objects = vec![
            object(root, &[], 1),
            object(kept, &[root], 1),
            object(kept_child, &[root, kept], 1),
            object(single, &[root], 1),
            object(gone, &[root], 1),
        ];
        let filler = "x".repeat(2000);
        for _ in 0..2000 {
            let mut o = object(id(), &[root, gone], 1);
            o.body = serde_json::json!({ "name": filler });
            objects.push(o);
        }
        store
            .begin_resync(Scope::Container(root), &objects, &[])
            .unwrap();
        let before = pragma(&store, "page_count");

        let scopes = HashSet::from([Scope::Own, Scope::Container(kept), Scope::Object(single)]);
        let deleted = store.move_to_scopes(&scopes).unwrap();

        assert_eq!(
            deleted, 2002,
            "the root, the space not kept and what was in it"
        );
        for held in [kept, kept_child, single] {
            assert!(store.object(held).unwrap().is_some());
        }
        for not in [root, gone] {
            assert!(store.object(not).unwrap().is_none());
        }
        let mut held = store.held_scopes().unwrap();
        held.sort_by_key(|s| format!("{s:?}"));
        assert_eq!(held, vec![Scope::Container(kept), Scope::Object(single)]);
        // The freed pages went back to the disk, from the database and its log alike.
        assert_eq!(pragma(&store, "freelist_count"), 0);
        let after = pragma(&store, "page_count");
        assert!(after * 10 < before, "{before} pages became {after}");
        let wal = folder.join(format!("{}-wal", crate::store::DATABASE_FILE));
        assert_eq!(std::fs::metadata(wal).map_or(0, |m| m.len()), 0);
    }

    #[test]
    fn moving_over_with_nothing_to_delete_leaves_the_file_alone() {
        let mut store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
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
                user: PrincipalId::from_uuid(Uuid::now_v7()),
                user_name: String::new(),
                pending: false,
            })
            .unwrap();
        let root = ObjectId::from_uuid(Uuid::now_v7());
        store
            .begin_resync(Scope::Container(root), &[object(root, &[], 1)], &[])
            .unwrap();
        let deleted = store
            .move_to_scopes(&HashSet::from([Scope::Container(root)]))
            .unwrap();
        assert_eq!(deleted, 0);
        assert!(store.object(root).unwrap().is_some());
    }

    #[test]
    fn a_place_is_unmade_until_the_server_answers() {
        let mut store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let space = ObjectId::generate();
        let made = store
            .enqueue(crate::mutation::Op::Create {
                object: space,
                type_name: builtin::space().as_str().to_owned(),
                parent: ObjectId::generate(),
                body: serde_json::json!({ "name": "Plans" }),
                owner: None,
                inherits: true,
                classification: None,
                retention_class: None,
            })
            .unwrap();
        assert_eq!(store.unmade().unwrap(), HashSet::from([space]));
        let committed = crate::mutation::Outcome::Committed {
            version: 1,
            seq: 10,
            grant: None,
            annotation: None,
        };
        store.record_outcome(made, &committed).unwrap();
        assert_eq!(store.unmade().unwrap(), HashSet::new());
    }
}
