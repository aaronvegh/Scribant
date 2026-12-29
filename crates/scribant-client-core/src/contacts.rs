//! External contacts: the people outside the org that mail comes from and goes to (spec 4.8,
//! decision 0100).
//!
//! Contacts are not in the directory (decision 0096). A screen that meets an id it cannot name
//! asks for it here. The server answers for the contacts the user may read, and the answer is
//! kept in the encrypted database, since a contact's address and name never change; an id the
//! server leaves out is asked again next time, as the user may come to read it.

use std::collections::BTreeSet;

use rusqlite::params;
use scribant_model::PrincipalId;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::client::Account;
use crate::error::{ClientError, Result};
use crate::store::{LocalStore, storage};

/// The most ids asked of the server at once, as it takes (`scribant_store::MAX_CONTACTS`).
const MAX_ASKED: usize = 1500;

/// Someone outside the org, as mail names them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ContactView {
    /// Their id, as mail names them.
    pub id: String,
    /// Their email address.
    pub address: String,
    /// Their name, if they were given one.
    pub name: Option<String>,
}

impl LocalStore {
    /// Keeps `contacts`.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn keep_contacts(&self, contacts: &[ContactView]) -> Result<()> {
        let mut insert = self
            .conn
            .prepare_cached(
                "INSERT INTO contacts (id, address, name) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (id) DO UPDATE SET address = excluded.address, name = excluded.name",
            )
            .map_err(storage)?;
        for c in contacts {
            let id: PrincipalId = c.id.parse().map_err(storage)?;
            insert
                .execute(params![id.as_uuid().as_bytes(), c.address, c.name])
                .map_err(storage)?;
        }
        Ok(())
    }

    /// Of `ids`, the contacts kept, in id order.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn kept_contacts(&self, ids: &BTreeSet<PrincipalId>) -> Result<Vec<ContactView>> {
        let mut select = self
            .conn
            .prepare_cached("SELECT address, name FROM contacts WHERE id = ?1")
            .map_err(storage)?;
        let mut found = Vec::new();
        for id in ids {
            let mut rows = select
                .query(params![id.as_uuid().as_bytes()])
                .map_err(storage)?;
            if let Some(row) = rows.next().map_err(storage)? {
                found.push(ContactView {
                    id: id.to_string(),
                    address: row.get(0).map_err(storage)?,
                    name: row.get(1).map_err(storage)?,
                });
            }
        }
        Ok(found)
    }
}

impl Account {
    /// Of the principals `ids` names, the external contacts the user may read, in id order:
    /// those kept on this device, and those the server names now. Ids that are not contacts,
    /// or that the user may not read, are left out; offline, so are contacts not yet kept.
    ///
    /// # Errors
    /// [`ClientError::Refused`] if an id is not one; the database failing.
    pub async fn contacts(&self, ids: &[String]) -> Result<Vec<ContactView>> {
        let ids = ids
            .iter()
            .map(|id| {
                id.parse::<PrincipalId>()
                    .map_err(|_| ClientError::Refused(format!("{id} is not an id")))
            })
            .collect::<Result<BTreeSet<_>>>()?;
        self.handle
            .call_async(move |shared| async move {
                let mut found = shared.with_store(|s| s.kept_contacts(&ids))?;
                let known: BTreeSet<String> = found.iter().map(|c| c.id.clone()).collect();
                let unknown: Vec<PrincipalId> = ids
                    .iter()
                    .filter(|id| !known.contains(&id.to_string()))
                    .copied()
                    .collect();
                if unknown.is_empty() {
                    return Ok(found);
                }
                let Ok(objects) = shared.online() else {
                    return Ok(found);
                };
                for chunk in unknown.chunks(MAX_ASKED) {
                    let mut request = objects.contacts_request();
                    let mut list = request
                        .get()
                        .init_ids(u32::try_from(chunk.len()).unwrap_or(u32::MAX));
                    for (i, id) in chunk.iter().enumerate() {
                        list.set(
                            u32::try_from(i).unwrap_or(u32::MAX),
                            id.as_uuid().as_bytes(),
                        );
                    }
                    let response = match request.send().promise.await {
                        Ok(response) => response,
                        Err(error) => match ClientError::from(error) {
                            // Offline part way: what is kept still names them.
                            ClientError::Network(_) => break,
                            error => return Err(error),
                        },
                    };
                    let mut named = Vec::new();
                    for c in response.get()?.get_contacts()? {
                        let id = scribant_proto::convert::uuid(c.get_id()?)
                            .map(PrincipalId::from_uuid)
                            .map_err(|e| ClientError::Protocol(e.to_string()))?;
                        let text = |t: capnp::text::Reader<'_>| {
                            t.to_string()
                                .map_err(|e| ClientError::Protocol(e.to_string()))
                        };
                        let name = text(c.get_name()?)?;
                        named.push(ContactView {
                            id: id.to_string(),
                            address: text(c.get_address()?)?,
                            name: (!name.is_empty()).then_some(name),
                        });
                    }
                    shared.with_store(|s| s.keep_contacts(&named))?;
                    found.extend(named);
                }
                found.sort_by(|a, b| a.id.cmp(&b.id));
                Ok(found)
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::store::tests::temp_folder;

    #[test]
    fn contacts_are_kept_and_found_by_id() {
        let store =
            LocalStore::open(&temp_folder(), &crate::secrets::Secret::random().unwrap()).unwrap();
        let (grace, linus, nobody) = (
            PrincipalId::generate(),
            PrincipalId::generate(),
            PrincipalId::generate(),
        );
        let kept = [
            ContactView {
                id: grace.to_string(),
                address: "grace@outside.example".into(),
                name: Some("Grace Hopper".into()),
            },
            ContactView {
                id: linus.to_string(),
                address: "linus@outside.example".into(),
                name: None,
            },
        ];
        store.keep_contacts(&kept).unwrap();
        // Kept twice, still one each.
        store.keep_contacts(&kept[..1]).unwrap();
        let found = store
            .kept_contacts(&[grace, linus, nobody].into_iter().collect())
            .unwrap();
        let mut want = kept.to_vec();
        want.sort_by_key(|c| c.id.parse::<PrincipalId>().unwrap());
        assert_eq!(found, want);
    }
}
