//! Docs' browser (spec 8.4, decisions 0094 and 0112): the spaces and folders the user can see,
//! and what is in one of them, or in one of Docs' lists: Recent, Starred and Shared with me.
//!
//! Everything here is read from what the device holds, with the user's changes that are not
//! final shown on top, so the browser works offline and shows a new folder or a rename at once.
//! Its views are live queries ([`crate::live`]).
//!
//! - **Recent** is what the user opened on this device, made or last changed, newest first.
//!   Opening is remembered on the device only.
//! - **Starred** is what the user starred, through the Docs app; a star is private.
//! - **Shared with me** is what the user reached by a share alone: a folder, document or file
//!   whose container the device does not hold, because the user cannot see it.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use rusqlite::params;
use scribant_model::{Object, ObjectId, PrincipalId, State, builtin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use ts_rs::TS;

use crate::chat::pending_of;
use crate::error::Result;
use crate::outbox::rfc3339;
use crate::store::{LocalStore, id_bytes, id_from, storage};

/// How many items Recent shows.
const RECENT: usize = 50;

/// What kind of container a place in the tree is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum DocsFolderKind {
    /// A space.
    Space,
    /// A folder.
    Folder,
    /// The user's My files.
    MyFiles,
    /// A space's templates (decision 0111).
    Templates,
}

/// A space, folder or other container in the browser's tree, with the folders in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocsFolderNode {
    /// Its id.
    pub id: String,
    /// Its name; empty for My files and a space's templates, which the UI names.
    pub name: String,
    /// What it is.
    pub kind: DocsFolderKind,
    /// The folders in it, and a space's templates last, by name.
    pub children: Vec<DocsFolderNode>,
    /// Whether some of what is shown is the user's own change, not yet final.
    pub pending: bool,
}

/// Docs' navigation: the user's My files, if the device holds it, and the spaces they can
/// see, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocsNavigation {
    /// My files, with its folders.
    pub my_files: Option<DocsFolderNode>,
    /// The spaces, with their folders.
    pub spaces: Vec<DocsFolderNode>,
}

/// Where the browser is: one of Docs' lists, or a container.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DocsPlace {
    /// What the user opened, made or changed lately.
    Recent,
    /// What the user starred.
    Starred,
    /// What the user reached by a share alone.
    Shared,
    /// A space, folder, My files or a space's templates.
    Folder {
        /// Its id.
        id: String,
    },
}

/// What an item in the browser is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum DocsItemKind {
    /// A folder.
    Folder,
    /// A Scribant document.
    Doc,
    /// A stored file.
    File,
}

/// Who can reach an item, as its row says it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum DocsAccess {
    /// Everyone in a space, as it inherits all the way up.
    Space {
        /// The space's name.
        name: String,
    },
    /// The user's own, in My files, shared only item by item.
    Mine,
    /// Only those it is shared with: it, or a folder it is in, stopped inheriting.
    Restricted,
    /// Shared with the user, from somewhere they cannot see.
    Shared,
}

/// A file someone has checked out (decision 0109).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocsCheckOut {
    /// Who holds it.
    pub by: String,
    /// Since when, in RFC 3339.
    pub at: String,
}

/// A folder, document or file, as the browser lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocsItemView {
    /// Its id.
    pub id: String,
    /// Its container.
    pub parent: Option<String>,
    /// Its name: a document's title.
    pub name: String,
    /// What it is.
    pub kind: DocsItemKind,
    /// A file's media type.
    pub media_type: Option<String>,
    /// A file's size, in bytes.
    #[ts(type = "number | null")]
    pub size: Option<u64>,
    /// How many items a folder holds, as the device knows them.
    pub items: Option<u32>,
    /// A file's version.
    pub file_version: Option<u32>,
    /// Whether a file has a thumbnail.
    pub thumbnail: bool,
    /// Who owns it.
    pub owner: String,
    /// When it was made, in RFC 3339.
    pub created: String,
    /// When it last changed, in RFC 3339.
    pub modified: String,
    /// Who last changed it.
    pub modified_by: String,
    /// Who can reach it.
    pub access: DocsAccess,
    /// Who has a file checked out.
    pub check_out: Option<DocsCheckOut>,
    /// Whether the user starred it.
    pub starred: bool,
    /// Whether some of what is shown is the user's own change, not yet final.
    pub pending: bool,
}

/// One container above a place, for its path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocsPathEntry {
    /// Its id.
    pub id: String,
    /// Its name; empty for My files and a space's templates.
    pub name: String,
    /// What it is.
    pub kind: DocsFolderKind,
}

/// What a place holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DocsListing {
    /// The place.
    pub place: DocsPlace,
    /// For a container: it, and the containers it is in, outermost first. Empty for a list,
    /// and for a container the device does not hold.
    pub path: Vec<DocsPathEntry>,
    /// Its items: for a container, folders first and then by name; for Recent, newest first;
    /// for the other lists, by name.
    pub items: Vec<DocsItemView>,
}

/// Every container and item the device holds that Docs shows, with the user's changes on top.
/// What Docs' views are made from, as the store holds it, for one user: made again only when
/// a write to Docs' objects or the user's stars has moved the count migration 22 keeps.
#[derive(Default)]
pub(crate) struct ShelfCache(RefCell<Option<(i64, PrincipalId, Arc<Stored>)>>);

/// Docs' live objects the store holds, messages' attachments aside, and the user's stars.
struct Stored {
    objects: HashMap<ObjectId, Object>,
    /// Each container's objects, by id.
    children: HashMap<ObjectId, Vec<ObjectId>>,
    attachments: HashSet<ObjectId>,
    starred: HashSet<ObjectId>,
}

/// What Docs shows: what the store holds, with the user's changes not yet final on top.
struct Shelf {
    user: PrincipalId,
    stored: Arc<Stored>,
    /// Objects as the user's changes show them, or hidden by them.
    shown: HashMap<ObjectId, Option<(Object, bool)>>,
    starred: HashSet<ObjectId>,
    /// The containers the user can view, as the directory names them: the device keeps only
    /// some of them (decision 0184).
    places: HashMap<ObjectId, Place>,
    /// Each container's containers in the directory.
    place_children: HashMap<ObjectId, Vec<ObjectId>>,
    /// The archived spaces (spec 10.1), which the sidebar leaves out: what is in one is still
    /// found by search, and opened to be read.
    archived: HashSet<ObjectId>,
}

/// A container as the directory names it.
struct Place {
    parent: Option<ObjectId>,
    kind: Option<DocsFolderKind>,
    name: String,
}

fn place_kind(type_name: &str) -> Option<DocsFolderKind> {
    if type_name == builtin::space().as_str() {
        Some(DocsFolderKind::Space)
    } else if type_name == builtin::folder().as_str() {
        Some(DocsFolderKind::Folder)
    } else if type_name == builtin::my_files().as_str() {
        Some(DocsFolderKind::MyFiles)
    } else if type_name == builtin::templates().as_str() {
        Some(DocsFolderKind::Templates)
    } else {
        None
    }
}

fn text(body: &Value, field: &str) -> Option<String> {
    body.get(field).and_then(Value::as_str).map(str::to_owned)
}

fn kind_of(object: &Object) -> Option<DocsItemKind> {
    let name = object.type_ref.name.as_str();
    if name == builtin::folder().as_str() {
        Some(DocsItemKind::Folder)
    } else if name == builtin::document().as_str() {
        Some(DocsItemKind::Doc)
    } else if name == builtin::file().as_str() {
        Some(DocsItemKind::File)
    } else {
        None
    }
}

fn container_kind(object: &Object) -> Option<DocsFolderKind> {
    let name = object.type_ref.name.as_str();
    if name == builtin::space().as_str() {
        Some(DocsFolderKind::Space)
    } else if name == builtin::folder().as_str() {
        Some(DocsFolderKind::Folder)
    } else if name == builtin::my_files().as_str() {
        Some(DocsFolderKind::MyFiles)
    } else if name == builtin::templates().as_str() {
        Some(DocsFolderKind::Templates)
    } else {
        None
    }
}

/// A name for sorting: case and accents aside, as the Finder sorts.
fn sort_key(name: &str) -> String {
    name.to_lowercase()
}

impl Shelf {
    fn make(store: &LocalStore, user: PrincipalId) -> Result<Self> {
        let stored = store.stored_docs(user)?;
        let mut shown = HashMap::new();
        for (id, change) in store.overlay(user)? {
            let change = change.filter(|(object, _)| {
                (container_kind(object).is_some() || kind_of(object).is_some())
                    && object.state == State::Live
                    && object
                        .parent
                        .is_none_or(|p| !stored.attachments.contains(&p))
            });
            shown.insert(id, change);
        }

        let mut starred = stored.starred.clone();
        let entries = store.outbox()?;
        for p in pending_of(&entries, builtin::DOCS_APP, "") {
            if p.name != "item.star" || p.refused {
                continue;
            }
            if let (Some(item), Some(on)) = (
                p.id("item"),
                p.input.get("starred").and_then(Value::as_bool),
            ) {
                if on {
                    starred.insert(item);
                } else {
                    starred.remove(&item);
                }
            }
        }
        let mut places = HashMap::new();
        let mut place_children: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        for entry in store.directory()?.map(|d| d.navigation).unwrap_or_default() {
            let Ok(id) = entry.id.parse::<ObjectId>() else {
                continue;
            };
            let parent = entry.parent.as_deref().and_then(|p| p.parse().ok());
            if let Some(parent) = parent {
                place_children.entry(parent).or_default().push(id);
            }
            places.insert(
                id,
                Place {
                    parent,
                    kind: place_kind(&entry.type_name),
                    name: entry.name,
                },
            );
        }
        Ok(Self {
            user,
            stored,
            shown,
            starred,
            places,
            place_children,
            archived: store.archived_spaces()?,
        })
    }

    fn get(&self, id: ObjectId) -> Option<(&Object, bool)> {
        match self.shown.get(&id) {
            Some(shown) => shown.as_ref().map(|(o, p)| (o, *p)),
            None => self.stored.objects.get(&id).map(|o| (o, false)),
        }
    }

    /// Every live object shown.
    fn all(&self) -> impl Iterator<Item = (&Object, bool)> {
        self.stored
            .objects
            .values()
            .filter(|o| !self.shown.contains_key(&o.id))
            .map(|o| (o, false))
            .chain(self.changed())
    }

    /// The objects the user's changes show.
    fn changed(&self) -> impl Iterator<Item = (&Object, bool)> {
        self.shown
            .values()
            .filter_map(|s| s.as_ref().map(|(o, p)| (o, *p)))
    }

    /// The live objects in `parent`.
    fn children(&self, parent: ObjectId) -> impl Iterator<Item = (&Object, bool)> {
        let held = self.stored.children.get(&parent);
        held.into_iter()
            .flatten()
            .filter_map(|id| self.get(*id))
            .chain(self.changed().filter(move |(o, _)| {
                // Brought in by the user's change, so not among those the store holds there.
                held.is_none_or(|ids| !ids.contains(&o.id))
            }))
            .filter(move |(o, _)| o.parent == Some(parent))
    }

    fn container_name(object: &Object) -> String {
        text(&object.body, "name").unwrap_or_default()
    }

    /// The containers of `kind` in `parent`: those held, as the user's changes show them, and
    /// those the directory names that the device does not hold, each with whether a change of
    /// the user's shows in it.
    fn containers_in(&self, parent: ObjectId, kind: DocsFolderKind) -> Vec<(ObjectId, bool)> {
        let mut found: Vec<(ObjectId, bool)> = self
            .children(parent)
            .filter(|(o, _)| container_kind(o) == Some(kind))
            .map(|(o, p)| (o.id, p))
            .collect();
        for id in self.place_children.get(&parent).into_iter().flatten() {
            let named = self.places.get(id).is_some_and(|p| p.kind == Some(kind));
            // One the device holds shows as the user's changes show it, hidden if they hide it.
            if named && !self.shown.contains_key(id) && !self.stored.objects.contains_key(id) {
                found.push((*id, false));
            }
        }
        found
    }

    /// A container's name: as held, or as the directory names it.
    fn name_of(&self, id: ObjectId) -> String {
        match self.get(id) {
            Some((object, _)) => Self::container_name(object),
            None => self
                .places
                .get(&id)
                .map(|p| p.name.clone())
                .unwrap_or_default(),
        }
    }

    /// A container's node, with the folders below it, and a space's templates.
    fn node(&self, id: ObjectId, pending: bool, kind: DocsFolderKind) -> DocsFolderNode {
        let mut folders = self.containers_in(id, DocsFolderKind::Folder);
        folders.sort_by_cached_key(|(f, _)| (sort_key(&self.name_of(*f)), *f));
        let mut children: Vec<DocsFolderNode> = folders
            .into_iter()
            .map(|(f, p)| self.node(f, p, DocsFolderKind::Folder))
            .collect();
        if kind == DocsFolderKind::Space {
            children.extend(
                self.containers_in(id, DocsFolderKind::Templates)
                    .into_iter()
                    .map(|(t, p)| self.node(t, p, DocsFolderKind::Templates)),
            );
        }
        DocsFolderNode {
            id: id.to_string(),
            name: match kind {
                DocsFolderKind::Space | DocsFolderKind::Folder => self.name_of(id),
                DocsFolderKind::MyFiles | DocsFolderKind::Templates => String::new(),
            },
            kind,
            children,
            pending,
        }
    }

    fn navigation(&self) -> DocsNavigation {
        let user = self.user.to_string();
        // The user's own My files: held, or the one the directory names, which is theirs, as
        // no one else's is in sight.
        let my_files = self
            .all()
            .find(|(o, _)| {
                container_kind(o) == Some(DocsFolderKind::MyFiles)
                    && text(&o.body, "user").as_deref() == Some(user.as_str())
            })
            .map(|(o, p)| (o.id, p))
            .or_else(|| {
                self.places
                    .iter()
                    .filter(|(_, p)| p.kind == Some(DocsFolderKind::MyFiles))
                    .map(|(id, _)| (*id, false))
                    .min()
            })
            .map(|(id, p)| self.node(id, p, DocsFolderKind::MyFiles));
        let mut ids: Vec<(ObjectId, bool)> = self
            .all()
            .filter(|(o, _)| container_kind(o) == Some(DocsFolderKind::Space))
            .map(|(o, p)| (o.id, p))
            .collect();
        for (id, place) in &self.places {
            if place.kind == Some(DocsFolderKind::Space)
                && !self.shown.contains_key(id)
                && !self.stored.objects.contains_key(id)
            {
                ids.push((*id, false));
            }
        }
        let mut spaces: Vec<DocsFolderNode> = ids
            .into_iter()
            .filter(|(id, _)| !self.archived.contains(id))
            .map(|(id, p)| self.node(id, p, DocsFolderKind::Space))
            .collect();
        spaces.sort_by_cached_key(|s| (sort_key(&s.name), s.id.clone()));
        DocsNavigation { my_files, spaces }
    }

    /// Who can reach `object`: the space it inherits from all the way up, My files, a stop
    /// on the way, or a share from somewhere the device does not hold.
    fn access(&self, object: &Object) -> DocsAccess {
        let mut at = object;
        loop {
            if !at.inherits {
                return DocsAccess::Restricted;
            }
            let Some((parent, _)) = at.parent.and_then(|p| self.get(p)) else {
                // A container the device does not hold: the directory names it if the user
                // can see it, and then reaches it as its space does.
                return at
                    .parent
                    .map_or(DocsAccess::Shared, |p| self.access_by_directory(p));
            };
            match container_kind(parent) {
                // A restricted space too: its members are who reach it.
                Some(DocsFolderKind::Space) => {
                    return DocsAccess::Space {
                        name: Self::container_name(parent),
                    };
                }
                Some(DocsFolderKind::MyFiles) => return DocsAccess::Mine,
                Some(DocsFolderKind::Templates | DocsFolderKind::Folder) => at = parent,
                None => return DocsAccess::Shared,
            }
        }
    }

    /// Who can reach what is in the container `id`, which the device does not hold, as the
    /// directory says: its space's members, the user alone in My files, or, out of sight, a
    /// share. The directory does not say whether a folder on the way stops inheriting.
    fn access_by_directory(&self, id: ObjectId) -> DocsAccess {
        let mut at = Some(id);
        let mut steps = 0;
        while let Some(current) = at {
            if let Some((object, _)) = self.get(current) {
                return match container_kind(object) {
                    Some(DocsFolderKind::Space) => DocsAccess::Space {
                        name: Self::container_name(object),
                    },
                    Some(DocsFolderKind::MyFiles) => DocsAccess::Mine,
                    _ if !object.inherits => DocsAccess::Restricted,
                    _ => {
                        at = object.parent;
                        continue;
                    }
                };
            }
            let Some(place) = self.places.get(&current) else {
                return DocsAccess::Shared;
            };
            match place.kind {
                Some(DocsFolderKind::Space) => {
                    return DocsAccess::Space {
                        name: place.name.clone(),
                    };
                }
                Some(DocsFolderKind::MyFiles) => return DocsAccess::Mine,
                _ => at = place.parent,
            }
            steps += 1;
            if steps > 64 {
                break;
            }
        }
        DocsAccess::Shared
    }

    fn item(&self, object: &Object, pending: bool, kind: DocsItemKind) -> DocsItemView {
        let body = &object.body;
        let number = |field: &str| body.get(field).and_then(Value::as_u64);
        let check_out = match (text(body, "checked_out_by"), text(body, "checked_out_at")) {
            (Some(by), Some(at)) => Some(DocsCheckOut { by, at }),
            _ => None,
        };
        DocsItemView {
            id: object.id.to_string(),
            parent: object.parent.map(|p| p.to_string()),
            name: match kind {
                DocsItemKind::Doc => text(body, "title"),
                DocsItemKind::Folder | DocsItemKind::File => text(body, "name"),
            }
            .unwrap_or_default(),
            kind,
            media_type: (kind == DocsItemKind::File)
                .then(|| text(body, "media_type"))
                .flatten(),
            size: (kind == DocsItemKind::File)
                .then(|| number("size"))
                .flatten(),
            items: (kind == DocsItemKind::Folder).then(|| {
                u32::try_from(
                    self.children(object.id)
                        .filter(|(o, _)| kind_of(o).is_some())
                        .count(),
                )
                .unwrap_or(u32::MAX)
            }),
            file_version: (kind == DocsItemKind::File)
                .then(|| number("file_version").and_then(|n| u32::try_from(n).ok()))
                .flatten(),
            thumbnail: body.get("thumbnail").and_then(Value::as_bool) == Some(true),
            owner: object.owner.to_string(),
            created: rfc3339(object.created_at),
            modified: rfc3339(object.modified_at),
            modified_by: object.modified_by.to_string(),
            access: self.access(object),
            check_out,
            starred: self.starred.contains(&object.id),
            pending,
        }
    }

    fn items<'a>(&self, objects: impl Iterator<Item = (&'a Object, bool)>) -> Vec<DocsItemView> {
        objects
            .filter_map(|(o, p)| kind_of(o).map(|k| self.item(o, p, k)))
            .collect()
    }

    /// A container and those it is in, outermost first: as held, or as the directory names
    /// them.
    fn path(&self, id: ObjectId) -> Vec<DocsPathEntry> {
        let mut path = Vec::new();
        let mut at = Some(id);
        while let Some(current) = at {
            let (kind, parent) = match self.get(current) {
                Some((object, _)) => (container_kind(object), object.parent),
                None => match self.places.get(&current) {
                    Some(place) => (place.kind, place.parent),
                    None => break,
                },
            };
            let Some(kind) = kind else {
                break;
            };
            path.push(DocsPathEntry {
                id: current.to_string(),
                name: match kind {
                    DocsFolderKind::Space | DocsFolderKind::Folder => self.name_of(current),
                    DocsFolderKind::MyFiles | DocsFolderKind::Templates => String::new(),
                },
                kind,
            });
            if path.len() > 64 {
                break;
            }
            at = parent;
        }
        path.reverse();
        path
    }
}

fn by_name(items: &mut [DocsItemView], folders_first: bool) {
    items.sort_by_cached_key(|i| {
        (
            folders_first && i.kind != DocsItemKind::Folder,
            sort_key(&i.name),
            i.id.clone(),
        )
    });
}

impl LocalStore {
    /// Docs' objects as the store holds them, for `user`: read again only when the count of
    /// changes to them has moved. One read inside a transaction is not kept, as what it read may
    /// yet be undone.
    fn stored_docs(&self, user: PrincipalId) -> Result<Arc<Stored>> {
        let changes: i64 = self
            .conn
            .prepare_cached("SELECT n FROM changed WHERE area = 'docs'")
            .and_then(|mut s| s.query_row([], |r| r.get(0)))
            .map_err(storage)?;
        if let Some((at, whose, stored)) = self.shelf.0.borrow().as_ref()
            && *at == changes
            && *whose == user
        {
            return Ok(Arc::clone(stored));
        }
        // A file in the org's Attachments container is a message's, not Docs'.
        let attachments: HashSet<ObjectId> = self
            .objects_of_type(builtin::attachments_container().as_str())?
            .iter()
            .map(|o| o.id)
            .collect();
        let mut objects = HashMap::new();
        let mut children: HashMap<ObjectId, Vec<ObjectId>> = HashMap::new();
        for kind in [
            builtin::space(),
            builtin::my_files(),
            builtin::templates(),
            builtin::folder(),
            builtin::document(),
            builtin::file(),
        ] {
            for object in self.objects_of_type(kind.as_str())? {
                if object.parent.is_some_and(|p| attachments.contains(&p)) {
                    continue;
                }
                if let Some(parent) = object.parent {
                    children.entry(parent).or_default().push(object.id);
                }
                objects.insert(object.id, object);
            }
        }
        let starred = self
            .annotations_of_kind(builtin::docs_starred().as_str())?
            .into_iter()
            .filter(|a| a.holder == Some(user))
            .map(|a| a.object)
            .collect();
        let stored = Arc::new(Stored {
            objects,
            children,
            attachments,
            starred,
        });
        if self.conn.is_autocommit() {
            *self.shelf.0.borrow_mut() = Some((changes, user, Arc::clone(&stored)));
        }
        Ok(stored)
    }

    /// Docs' navigation, for `user`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn docs_navigation(&self, user: PrincipalId) -> Result<DocsNavigation> {
        Ok(Shelf::make(self, user)?.navigation())
    }

    /// What `place` holds, for `user`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn docs_listing(&self, user: PrincipalId, place: &DocsPlace) -> Result<DocsListing> {
        self.docs_listing_with(user, place, &[])
    }

    /// Docs' listing of `place`, with `shared` the server's Shared with me, as last asked
    /// (decision 0184): what the device does not hold of it shows too.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn docs_listing_with(
        &self,
        user: PrincipalId,
        place: &DocsPlace,
        shared: &[Object],
    ) -> Result<DocsListing> {
        let held = Shelf::make(self, user)?;
        let (path, items) = match place {
            DocsPlace::Folder { id } => match id.parse::<ObjectId>() {
                Ok(id) => {
                    let mut items = held.items(held.children(id));
                    by_name(&mut items, true);
                    (held.path(id), items)
                }
                Err(_) => (Vec::new(), Vec::new()),
            },
            DocsPlace::Starred => {
                let mut items = held.items(held.starred.iter().filter_map(|id| held.get(*id)));
                by_name(&mut items, true);
                (Vec::new(), items)
            }
            // What the server says is shared with the user alone, as held if it is, and what
            // the device holds whose container the user cannot see: neither held nor named by
            // the directory.
            DocsPlace::Shared => {
                let mut items = held.items(held.all().filter(|(o, _)| {
                    o.parent
                        .is_some_and(|p| held.get(p).is_none() && !held.places.contains_key(&p))
                }));
                let listed: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
                let unheld = shared.iter().filter(|o| {
                    o.state == State::Live
                        && !listed.contains(&o.id.to_string())
                        && held.get(o.id).is_none()
                        && !held.shown.contains_key(&o.id)
                });
                items.extend(held.items(unheld.map(|o| (o, false))));
                let more = shared
                    .iter()
                    .filter_map(|o| held.get(o.id))
                    .filter(|(o, _)| !listed.contains(&o.id.to_string()));
                items.extend(held.items(more));
                by_name(&mut items, true);
                (Vec::new(), items)
            }
            DocsPlace::Recent => (Vec::new(), self.recent(&held)?),
        };
        Ok(DocsListing {
            place: place.clone(),
            path,
            items,
        })
    }

    /// Recent: documents and files the user opened here, made or last changed, newest first.
    fn recent(&self, held: &Shelf) -> Result<Vec<DocsItemView>> {
        let opened = self.docs_opened()?;
        let mut when: BTreeMap<ObjectId, OffsetDateTime> = BTreeMap::new();
        for (object, _) in held.all() {
            if !matches!(
                kind_of(object),
                Some(DocsItemKind::Doc | DocsItemKind::File)
            ) {
                continue;
            }
            let mut latest = opened.get(&object.id).copied();
            if object.modified_by == held.user {
                latest = latest.max(Some(object.modified_at));
            }
            if object.created_by == held.user {
                latest = latest.max(Some(object.created_at));
            }
            if let Some(at) = latest {
                when.insert(object.id, at);
            }
        }
        let mut order: Vec<(ObjectId, OffsetDateTime)> = when.into_iter().collect();
        order.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        order.truncate(RECENT);
        Ok(held.items(order.iter().filter_map(|(id, _)| held.get(*id))))
    }

    /// Recent's first `most` documents and files for Home (decision 0113), each with the
    /// containers it is in, outermost first.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn home_documents(
        &self,
        user: PrincipalId,
        most: usize,
    ) -> Result<Vec<crate::home::HomeDocument>> {
        let held = Shelf::make(self, user)?;
        let mut items = self.recent(&held)?;
        items.truncate(most);
        Ok(items
            .into_iter()
            .map(|item| {
                let path = item
                    .parent
                    .as_deref()
                    .and_then(|p| p.parse::<ObjectId>().ok())
                    .map(|p| held.path(p))
                    .unwrap_or_default();
                crate::home::HomeDocument { item, path }
            })
            .collect())
    }

    /// When the user last opened each document or file on this device.
    fn docs_opened(&self) -> Result<HashMap<ObjectId, OffsetDateTime>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT object, at FROM docs_opened")
            .map_err(storage)?;
        let rows = statement
            .query_map([], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?)))
            .map_err(storage)?;
        let mut opened = HashMap::new();
        for row in rows {
            let (id, at) = row.map_err(storage)?;
            let at = OffsetDateTime::from_unix_timestamp_nanos(i128::from(at) * 1000)
                .map_err(storage)?;
            opened.insert(id_from(&id)?, at);
        }
        Ok(opened)
    }

    /// Remembers that the user opened a document or file now, for Recent.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn docs_open(&self, object: ObjectId, at: OffsetDateTime) -> Result<()> {
        let micros = i64::try_from(at.unix_timestamp_nanos() / 1000).map_err(storage)?;
        self.conn
            .execute(
                "INSERT INTO docs_opened (object, at) VALUES (?1, ?2)
                 ON CONFLICT (object) DO UPDATE SET at = excluded.at",
                params![id_bytes(object), micros],
            )
            .map_err(storage)?;
        Ok(())
    }
}

impl crate::client::Account {
    /// Remembers that the user opened a document or file, for Recent.
    ///
    /// # Errors
    /// [`crate::ClientError::NotAllowed`] if `object` is not an id;
    /// [`crate::ClientError::Storage`] if the database cannot be written.
    pub async fn docs_opened(&self, object: &str) -> Result<()> {
        let object = crate::client::parse_id(object)?;
        self.handle
            .call(move |shared| {
                shared.with_store(|s| s.docs_open(object, OffsetDateTime::now_utc()))?;
                shared.changed(crate::view::Change::Objects {
                    account: shared.view()?.id,
                });
                Ok(())
            })
            .await
    }

    /// Stars a folder, document or file for the user, or unstars it, through the Docs app.
    ///
    /// # Errors
    /// [`crate::ClientError::NotAllowed`] if `item` is not an id;
    /// [`crate::ClientError::Storage`] if the outbox cannot be written.
    pub async fn star_item(&self, item: &str, starred: bool) -> Result<()> {
        let item = crate::client::parse_id(item)?;
        self.enqueue(crate::mutation::Op::Act {
            object: item,
            app: builtin::DOCS_APP.to_owned(),
            name: "item.star".to_owned(),
            target: None,
            input: serde_json::json!({ "item": item.to_string(), "starred": starred }),
        })
        .await
        .map(drop)
    }

    /// Moves an object into another container, through the outbox.
    ///
    /// # Errors
    /// [`crate::ClientError::NotAllowed`] if an id is not one;
    /// [`crate::ClientError::Storage`] if the outbox cannot be written.
    pub async fn move_object(&self, object: &str, parent: &str) -> Result<()> {
        let object = crate::client::parse_id(object)?;
        let parent = crate::client::parse_id(parent)?;
        let base = self.base(object).await?;
        self.enqueue(crate::mutation::Op::Move {
            object,
            base,
            parent,
        })
        .await
        .map(drop)
    }

    /// Lets grants flow down to a folder from its container, or stops them (spec 4.10), as a
    /// manager may; only containers have the choice. Stopping keeps a copy of what it
    /// inherited, so nobody loses access until someone removes them.
    ///
    /// # Errors
    /// [`crate::ClientError::NotAllowed`] if `object` is not an id;
    /// [`crate::ClientError::Storage`] if the outbox cannot be written.
    pub async fn set_inherits(&self, object: &str, inherits: bool) -> Result<()> {
        let object = crate::client::parse_id(object)?;
        let base = self.base(object).await?;
        self.enqueue(crate::mutation::Op::SetInherits {
            object,
            base,
            inherits,
            capped: false,
            copy_inherited: !inherits,
        })
        .await
        .map(drop)
    }
}
