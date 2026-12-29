//! Archived spaces (spec 10.1): a space an Owner, an Admin or one of its Managers archived can
//! be read and not changed, with everything in it. The server refuses the changes; here the
//! apps learn which spaces they are, so that Chat, Docs and Issues leave them out of their
//! sidebars and show what is in them as archived. Search still finds it.

use std::collections::{HashMap, HashSet};

use scribant_model::{ObjectId, builtin};

use crate::error::Result;
use crate::store::LocalStore;

/// The lifecycle state of an archived space, as of an archived channel.
const ARCHIVED: &str = "archived";

impl LocalStore {
    /// The spaces the person can see that are archived. The directory names every space, and
    /// the device holds some of them (decision 0184): where it has both, the newer decides.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub(crate) fn archived_spaces(&self) -> Result<HashSet<ObjectId>> {
        let space = builtin::space();
        let mut known: HashMap<ObjectId, (u64, bool)> = self
            .directory()?
            .map(|d| d.navigation)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.type_name == space.as_str())
            .filter_map(|e| {
                let archived = e.lifecycle.as_deref() == Some(ARCHIVED);
                Some((e.id.parse().ok()?, (e.version, archived)))
            })
            .collect();
        for held in self.objects_of_type(space.as_str())? {
            let archived = held.lifecycle_state.as_deref() == Some(ARCHIVED);
            let newer = known
                .get(&held.id)
                .is_none_or(|(version, _)| held.version >= *version);
            if newer {
                known.insert(held.id, (held.version, archived));
            }
        }
        Ok(known
            .into_iter()
            .filter(|(_, (_, archived))| *archived)
            .map(|(id, _)| id)
            .collect())
    }
}
