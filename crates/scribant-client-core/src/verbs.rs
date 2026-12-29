//! The user's verbs on an object (decision 0059), so that a screen offers only what they may
//! do: Chat's composer in an announcement channel, Pin, Delete on someone else's message.
//!
//! The server decides access, and checks every change when it is made (spec 2.3), so what is
//! kept here only chooses what to offer. The client asks the server, as it does for grants
//! (decision 0043), because a change of role sends no event the client sees. The last answer
//! is kept in the encrypted database, with the object, so that a screen still knows offline;
//! it goes when the object does, as when the user loses access to it.

use std::collections::BTreeSet;

use rusqlite::{OptionalExtension as _, params};
use scribant_model::ObjectId;
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use ts_rs::TS;

use crate::client::{Account, parse_id};
use crate::error::{ClientError, Result};
use crate::store::{LocalStore, id_bytes, storage};

/// The user's verbs on an object, from the server now or as last known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct VerbsView {
    /// Core verbs such as `edit` and `create_child`, and the type's own, by name, sorted.
    pub verbs: Vec<String>,
    /// Whether the server gave them now; false when this device is offline and they are as
    /// they were when last asked.
    pub current: bool,
}

impl LocalStore {
    /// Keeps the user's verbs on `object`, if this device holds it; one it does not hold has
    /// nothing to keep them with.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn keep_verbs(
        &self,
        object: ObjectId,
        verbs: &BTreeSet<String>,
        now: OffsetDateTime,
    ) -> Result<()> {
        let json = serde_json::to_string(verbs).map_err(storage)?;
        self.conn
            .execute(
                "INSERT INTO verbs (object, verbs, asked_at) \
                 SELECT ?1, ?2, ?3 WHERE EXISTS (SELECT 1 FROM objects WHERE id = ?1) \
                 ON CONFLICT (object) DO UPDATE SET verbs = excluded.verbs, asked_at = excluded.asked_at",
                params![id_bytes(object), json, now.unix_timestamp()],
            )
            .map(|_| ())
            .map_err(storage)
    }

    /// The user's verbs on `object` as last asked, if they were.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn kept_verbs(&self, object: ObjectId) -> Result<Option<BTreeSet<String>>> {
        let json: Option<String> = self
            .conn
            .query_row(
                "SELECT verbs FROM verbs WHERE object = ?1",
                [id_bytes(object)],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage)?;
        json.map(|j| serde_json::from_str(&j).map_err(storage))
            .transpose()
    }
}

impl Account {
    /// The user's verbs on `object`: the server's answer when online, which is kept; otherwise
    /// the answer last kept.
    ///
    /// # Errors
    /// [`ClientError::Network`] when offline with nothing kept; [`ClientError::Refused`] if the
    /// user cannot view the object.
    pub async fn verbs(&self, object: &str) -> Result<VerbsView> {
        let object = parse_id(object)?;
        self.handle
            .call_async(move |shared| async move {
                let asked = match shared.online() {
                    Ok(objects) => {
                        let mut request = objects.verbs_request();
                        request.get().set_id(object.as_uuid().as_bytes());
                        match request.send().promise.await {
                            Ok(response) => {
                                let mut verbs = BTreeSet::new();
                                for verb in response.get()?.get_verbs()? {
                                    verbs.insert(
                                        verb?
                                            .to_string()
                                            .map_err(|e| ClientError::Protocol(e.to_string()))?,
                                    );
                                }
                                Ok(verbs)
                            }
                            Err(error) => Err(ClientError::from(error)),
                        }
                    }
                    Err(error) => Err(error),
                };
                match asked {
                    Ok(verbs) => {
                        let now = OffsetDateTime::now_utc();
                        shared.with_store(|s| s.keep_verbs(object, &verbs, now))?;
                        Ok(VerbsView {
                            verbs: verbs.into_iter().collect(),
                            current: true,
                        })
                    }
                    Err(ClientError::Network(reason)) => {
                        match shared.with_store(|s| s.kept_verbs(object))? {
                            Some(verbs) => Ok(VerbsView {
                                verbs: verbs.into_iter().collect(),
                                current: false,
                            }),
                            None => Err(ClientError::Network(reason)),
                        }
                    }
                    Err(error) => Err(error),
                }
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::store::tests::{object, temp_folder};

    #[test]
    fn verbs_are_kept_with_their_object_and_go_with_it() {
        let mut store =
            LocalStore::open(&temp_folder(), &crate::secrets::Secret::random().unwrap()).unwrap();
        let (root, channel, elsewhere) = (
            ObjectId::generate(),
            ObjectId::generate(),
            ObjectId::generate(),
        );
        store
            .apply_objects(&[object(root, &[], 1), object(channel, &[root], 1)], &[])
            .unwrap();
        let now = OffsetDateTime::now_utc();
        let mut verbs: BTreeSet<String> = ["view", "comment"].map(String::from).into();
        store.keep_verbs(channel, &verbs, now).unwrap();
        assert_eq!(store.kept_verbs(channel).unwrap(), Some(verbs.clone()));

        // A later answer replaces the earlier one.
        verbs.insert("create_child".into());
        store.keep_verbs(channel, &verbs, now).unwrap();
        assert_eq!(store.kept_verbs(channel).unwrap(), Some(verbs.clone()));

        // Nothing is kept for an object this device does not hold.
        store.keep_verbs(elsewhere, &verbs, now).unwrap();
        assert_eq!(store.kept_verbs(elsewhere).unwrap(), None);

        // Losing the object forgets them; the server names it with what it is in.
        store.forget(&[root, channel]).unwrap();
        assert_eq!(store.kept_verbs(channel).unwrap(), None);
    }
}
