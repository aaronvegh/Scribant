//! What a change touched (spec 9.4; Phase 4's stabilisation, step 2): the parts of the org it
//! changed, and the objects, each with the containers above it. A change wakes only the live
//! queries that read what it touched, so a message arriving in one channel does not make Mail,
//! Docs, Issues or another conversation be read again.
//!
//! What a change cannot be placed in a part, such as a space, the org root or a type this
//! client does not know, is in [`Area::Other`], which every query reads: a change the client
//! cannot account for wakes everything, as every change did before.

use std::collections::HashSet;

use scribant_model::{Annotation, Object, ObjectId};
use serde_json::Value;

use crate::error::Result;
use crate::mutation::{Mutation, Op};
use crate::store::{AnnotationUpdate, LocalStore};

/// A part of the org that live queries read as a whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Area {
    /// Conversations, messages and what is kept on them.
    Chat = 1,
    /// Mailboxes, mail and what is kept on it.
    Mail = 1 << 1,
    /// Issue lists, milestones, issues and comments.
    Issues = 1 << 2,
    /// Documents, folders, templates and what the user opened or starred.
    Docs = 1 << 3,
    /// Files, among them the attachments of messages, mail and issues.
    Files = 1 << 4,
    /// The user's notifications.
    Notifications = 1 << 5,
    /// Anything else: spaces, the org root and what is kept on it, unknown types.
    Other = 1 << 6,
}

impl Area {
    /// The part an object type or annotation kind belongs to.
    pub(crate) fn of_name(name: &str) -> Self {
        let within = |app: &str| {
            name.strip_prefix(app)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        };
        match name {
            "coldline.notification" => Self::Notifications,
            "coldline.files.file" => Self::Files,
            "coldline.files.folder" | "coldline.files.my_files" | "coldline.attachments" => {
                Self::Docs
            }
            _ if within("coldline.chat") => Self::Chat,
            _ if within("coldline.mail") => Self::Mail,
            _ if within("coldline.issues") => Self::Issues,
            _ if within("coldline.docs") => Self::Docs,
            _ => Self::Other,
        }
    }

    /// The part an app's actions change, by the app's name.
    fn of_app(app: &str) -> Self {
        match app {
            "coldline.chat" => Self::Chat,
            "coldline.mail" => Self::Mail,
            "coldline.issues" => Self::Issues,
            "coldline.docs" => Self::Docs,
            _ => Self::Other,
        }
    }
}

/// What a change touched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Touched {
    /// Whether it may have touched anything: what the client could not account for.
    all: bool,
    areas: u8,
    /// The objects changed, annotated or named, each with every container above it.
    ids: HashSet<ObjectId>,
}

impl Touched {
    /// Anything at all.
    pub(crate) fn everything() -> Self {
        Self {
            all: true,
            ..Self::default()
        }
    }

    /// One part, and no object in particular.
    pub(crate) fn area(area: Area) -> Self {
        Self {
            areas: area as u8,
            ..Self::default()
        }
    }

    /// Whether it touched any of `areas`.
    pub(crate) fn any(&self, areas: &[Area]) -> bool {
        self.all || areas.iter().any(|a| self.areas & (*a as u8) != 0)
    }

    /// Whether it touched `id`, or something inside it, in any of `areas`.
    pub(crate) fn within(&self, id: ObjectId, areas: &[Area]) -> bool {
        self.all || (self.any(areas) && self.ids.contains(&id))
    }

    /// `areas`, at `ids`: for tests.
    #[cfg(test)]
    pub(crate) fn of(areas: &[Area], ids: &[ObjectId]) -> Self {
        Self {
            all: false,
            areas: areas.iter().fold(0, |all, a| all | *a as u8),
            ids: ids.iter().copied().collect(),
        }
    }

    /// Adds what `other` touched.
    pub(crate) fn merge(&mut self, other: Self) {
        if other.all {
            *self = Self::everything();
        } else if !self.all {
            self.areas |= other.areas;
            self.ids.extend(other.ids);
        }
    }

    fn add(&mut self, area: Area) {
        self.areas |= area as u8;
    }

    /// Adds the ids chosen here for direct conversations the people already had wherever it
    /// touched the conversation each became, since a screen may still watch one by the id it
    /// chose (spec 8.2).
    fn follow_moves(mut self, store: &LocalStore) -> Result<Self> {
        if !self.all {
            for (from, to) in store.moved()? {
                if self.ids.contains(&to) {
                    self.ids.insert(from);
                }
            }
        }
        Ok(self)
    }

    /// Adds `id` and the containers above it, as `path` gives them.
    fn place(&mut self, id: ObjectId, path: &[ObjectId]) {
        self.ids.insert(id);
        self.ids.extend(path.iter().copied());
    }

    /// Adds `id` and the containers above it, as the store holds it; just `id` when it does
    /// not hold it yet.
    fn place_held(&mut self, store: &LocalStore, id: ObjectId) -> Result<Option<Object>> {
        let held = store.object(id)?;
        match &held {
            Some(object) => {
                self.place(id, &object.path);
                if let Some(parent) = object.parent {
                    self.ids.insert(parent);
                }
            }
            None => {
                self.ids.insert(id);
            }
        }
        Ok(held)
    }

    /// What objects and annotation changes from the server touch, read before they are
    /// applied: an annotation cleared is known only by its id until then.
    ///
    /// # Errors
    /// If the store cannot be read.
    pub(crate) fn by_events(
        store: &LocalStore,
        objects: &[Object],
        changes: &[AnnotationUpdate],
    ) -> Result<Self> {
        let mut touched = Self::default();
        for object in objects {
            touched.add(Area::of_name(object.type_ref.name.as_str()));
            touched.place(object.id, &object.path);
            if let Some(parent) = object.parent {
                touched.ids.insert(parent);
            }
            // One moved is also taken out of where it was.
            if let Some(before) = touched.place_held(store, object.id)?
                && before.parent != object.parent
            {
                touched.add(Area::Other);
            }
        }
        for change in changes {
            let annotation: Option<Annotation> = match change {
                AnnotationUpdate::Set(annotation) => Some(annotation.clone()),
                AnnotationUpdate::Cleared(id) => store.annotation(*id)?,
            };
            // One cleared that the client never held changes nothing it shows.
            let Some(annotation) = annotation else {
                continue;
            };
            touched.add(Area::of_name(annotation.kind.as_str()));
            let arriving = objects.iter().find(|o| o.id == annotation.object);
            match arriving {
                Some(object) => touched.place(object.id, &object.path),
                None => {
                    touched.place_held(store, annotation.object)?;
                }
            }
        }
        touched.follow_moves(store)
    }

    /// What changes the user made, not yet final, touch: what they show as until the server's
    /// own copy is in hand.
    ///
    /// # Errors
    /// If the store cannot be read.
    pub(crate) fn by_mutations<'a>(
        store: &LocalStore,
        mutations: impl IntoIterator<Item = &'a Mutation>,
    ) -> Result<Self> {
        let mut touched = Self::default();
        for mutation in mutations {
            touched.op(store, &mutation.op)?;
        }
        touched.follow_moves(store)
    }

    fn op(&mut self, store: &LocalStore, op: &Op) -> Result<()> {
        let object = op.object();
        let held = self.place_held(store, object)?;
        match op {
            Op::Act { app, input, .. } => {
                self.add(Area::of_app(app));
                // The objects it names, such as the conversation a message is posted in.
                if let Value::Object(fields) = input {
                    for value in fields.values() {
                        if let Some(id) = value.as_str().and_then(|s| s.parse().ok()) {
                            self.place_held(store, id)?;
                        }
                    }
                }
            }
            Op::Annotate { kind, .. } | Op::ClearAnnotation { kind, .. } => {
                self.add(Area::of_name(kind));
            }
            Op::Create {
                type_name, parent, ..
            } => {
                self.add(Area::of_name(type_name));
                self.place_held(store, *parent)?;
            }
            Op::Move { parent, .. } => {
                self.add(Area::Other);
                self.place_held(store, *parent)?;
            }
            _ => match held {
                Some(object) => self.add(Area::of_name(object.type_ref.name.as_str())),
                None => self.add(Area::Other),
            },
        }
        Ok(())
    }
}
