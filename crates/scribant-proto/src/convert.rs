//! Moving `scribant-model` values in and out of protocol messages. Every reader here parses
//! network input: it checks lengths and formats, and fails rather than guess.

use scribant_model::{
    Annotation, AnnotationChange, AnnotationId, Object, ObjectId, OrgId, PrincipalId, State, Trash,
    TypeRef,
};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::scribant_capnp::{annotation, annotation_change, object};

/// The largest body sent inside an event, snapshot or `get`, as JSON bytes. Larger bodies are
/// marked omitted, and the client reads them in parts (spec 5.6, decision 0010).
pub const BODY_INLINE_BYTES: usize = 64 * 1024;

/// The largest part of a body `readBody` returns.
pub const BODY_CHUNK_BYTES: usize = 512 * 1024;

/// A message that does not hold what the protocol says it must.
#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    /// Cap'n Proto could not read the message.
    #[error(transparent)]
    Capnp(#[from] capnp::Error),
    /// An enum or union value this build does not know.
    #[error("a value this server does not know: {0}")]
    NotInSchema(#[from] capnp::NotInSchema),
    /// An id that is not 16 bytes.
    #[error("an id must be 16 bytes")]
    BadId,
    /// A time out of range.
    #[error("a time is out of range")]
    BadTime,
    /// Text that is not valid UTF-8 or not valid JSON where JSON is expected.
    #[error("{0}")]
    BadText(String),
}

/// The result of reading a message.
pub type Result<T, E = ProtoError> = std::result::Result<T, E>;

/// Reads a 16-byte id.
///
/// # Errors
/// If it is not 16 bytes.
pub fn uuid(data: &[u8]) -> Result<Uuid> {
    Uuid::from_slice(data).map_err(|_| ProtoError::BadId)
}

/// Reads an id that may be empty, for none.
///
/// # Errors
/// If it is neither empty nor 16 bytes.
pub fn optional_uuid(data: &[u8]) -> Result<Option<Uuid>> {
    if data.is_empty() {
        Ok(None)
    } else {
        uuid(data).map(Some)
    }
}

/// Reads text.
///
/// # Errors
/// If it is not UTF-8.
pub fn text(reader: capnp::text::Reader<'_>) -> Result<String> {
    reader
        .to_string()
        .map_err(|e| ProtoError::BadText(e.to_string()))
}

/// Reads text that may be empty, for none.
///
/// # Errors
/// If it is not UTF-8.
pub fn optional_text(reader: capnp::text::Reader<'_>) -> Result<Option<String>> {
    let text = text(reader)?;
    Ok((!text.is_empty()).then_some(text))
}

/// Reads JSON text.
///
/// # Errors
/// If it is not UTF-8 or not JSON.
pub fn json(reader: capnp::text::Reader<'_>) -> Result<serde_json::Value> {
    let bytes = reader.as_bytes();
    serde_json::from_slice(bytes).map_err(|e| ProtoError::BadText(format!("invalid JSON: {e}")))
}

/// A time as microseconds since the Unix epoch.
#[must_use]
pub fn micros(at: OffsetDateTime) -> i64 {
    i64::try_from(at.unix_timestamp_nanos() / 1000).unwrap_or(i64::MAX)
}

/// Reads microseconds since the Unix epoch.
///
/// # Errors
/// If it is out of range.
pub fn from_micros(micros: i64) -> Result<OffsetDateTime> {
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(micros) * 1000)
        .map_err(|_| ProtoError::BadTime)
}

/// Writes an object. Its body goes inline if its JSON is at most `inline` bytes; otherwise it
/// is marked omitted.
pub fn write_object(mut b: object::Builder<'_>, o: &Object, inline: usize) {
    b.set_id(o.id.as_uuid().as_bytes());
    b.set_type(o.type_ref.name.as_str());
    b.set_type_version(o.type_ref.version);
    if let Some(parent) = o.parent {
        b.set_parent(parent.as_uuid().as_bytes());
    }
    {
        let mut path = b.reborrow().init_path(len(o.path.len()));
        for (i, id) in o.path.iter().enumerate() {
            path.set(len(i), id.as_uuid().as_bytes());
        }
    }
    b.set_version(o.version);
    b.set_created_at(micros(o.created_at));
    b.set_created_by(o.created_by.as_uuid().as_bytes());
    b.set_modified_at(micros(o.modified_at));
    b.set_modified_by(o.modified_by.as_uuid().as_bytes());
    b.set_owner(o.owner.as_uuid().as_bytes());
    b.set_inherits(o.inherits);
    b.set_inherits_capped(o.inherits_capped);
    b.set_retention_class(o.retention_class.as_deref().unwrap_or(""));
    b.set_classification(o.classification.as_deref().unwrap_or(""));
    b.set_state(match o.state {
        State::Live => object::State::Live,
        State::Trashed => object::State::Trashed,
        State::Purged => object::State::Purged,
    });
    if let Some(trash) = &o.trash {
        let mut t = b.reborrow().init_trash();
        t.set_at(micros(trash.at));
        t.set_by(trash.by.as_uuid().as_bytes());
        t.set_root(trash.root.as_uuid().as_bytes());
    }
    b.set_lifecycle_state(o.lifecycle_state.as_deref().unwrap_or(""));
    b.set_legal_hold(o.legal_hold);
    let body = o.body.to_string();
    if body.len() <= inline {
        b.set_body(body.as_str());
    } else {
        b.set_body_omitted(true);
    }
}

/// Reads an object of `org`. An omitted body reads as JSON null.
///
/// # Errors
/// If any part of it is malformed.
pub fn read_object(org: OrgId, r: object::Reader<'_>) -> Result<Object> {
    let name = text(r.get_type()?)?;
    let type_ref = TypeRef {
        name: name
            .parse()
            .map_err(|_| ProtoError::BadText(format!("not a type name: {name:?}")))?,
        version: r.get_type_version(),
    };
    let mut path = Vec::new();
    for id in r.get_path()? {
        path.push(ObjectId::from_uuid(uuid(id?)?));
    }
    let trash = if r.has_trash() && r.get_trash()?.get_at() != 0 {
        let t = r.get_trash()?;
        Some(Trash {
            at: from_micros(t.get_at())?,
            by: PrincipalId::from_uuid(uuid(t.get_by()?)?),
            root: ObjectId::from_uuid(uuid(t.get_root()?)?),
        })
    } else {
        None
    };
    Ok(Object {
        id: ObjectId::from_uuid(uuid(r.get_id()?)?),
        org,
        type_ref,
        parent: optional_uuid(r.get_parent()?)?.map(ObjectId::from_uuid),
        path,
        version: r.get_version(),
        created_at: from_micros(r.get_created_at())?,
        created_by: PrincipalId::from_uuid(uuid(r.get_created_by()?)?),
        modified_at: from_micros(r.get_modified_at())?,
        modified_by: PrincipalId::from_uuid(uuid(r.get_modified_by()?)?),
        owner: PrincipalId::from_uuid(uuid(r.get_owner()?)?),
        inherits: r.get_inherits(),
        inherits_capped: r.get_inherits_capped(),
        retention_class: optional_text(r.get_retention_class()?)?,
        classification: optional_text(r.get_classification()?)?,
        state: match r.get_state()? {
            object::State::Live => State::Live,
            object::State::Trashed => State::Trashed,
            object::State::Purged => State::Purged,
        },
        trash,
        lifecycle_state: optional_text(r.get_lifecycle_state()?)?,
        legal_hold: r.get_legal_hold(),
        body: if r.get_body_omitted() {
            serde_json::Value::Null
        } else {
            json(r.get_body()?)?
        },
    })
}

/// Writes an annotation (decision 0028).
pub fn write_annotation(mut b: annotation::Builder<'_>, a: &Annotation) {
    b.set_id(a.id.as_uuid().as_bytes());
    b.set_object(a.object.as_uuid().as_bytes());
    b.set_kind(a.kind.as_str());
    if let Some(holder) = a.holder {
        b.set_holder(holder.as_uuid().as_bytes());
    }
    b.set_key(a.key.as_str());
    b.set_shared(a.shared);
    b.set_value(a.value.to_string().as_str());
    b.set_version(a.version);
    b.set_set_at(micros(a.set_at));
    b.set_set_by(a.set_by.as_uuid().as_bytes());
}

/// Reads an annotation. Only its form is checked here; its value is checked against its kind
/// by whoever knows the kind.
///
/// # Errors
/// If any part of it is malformed.
pub fn read_annotation(r: annotation::Reader<'_>) -> Result<Annotation> {
    let kind = text(r.get_kind()?)?;
    let version = r.get_version();
    if version == 0 {
        return Err(ProtoError::BadText(
            "an annotation's version starts at 1".into(),
        ));
    }
    Ok(Annotation {
        id: AnnotationId::from_uuid(uuid(r.get_id()?)?),
        object: ObjectId::from_uuid(uuid(r.get_object()?)?),
        kind: kind
            .parse()
            .map_err(|_| ProtoError::BadText(format!("not a kind of annotation: {kind:?}")))?,
        holder: optional_uuid(r.get_holder()?)?.map(PrincipalId::from_uuid),
        key: text(r.get_key()?)?,
        shared: r.get_shared(),
        value: json(r.get_value()?)?,
        version,
        set_at: from_micros(r.get_set_at())?,
        set_by: PrincipalId::from_uuid(uuid(r.get_set_by()?)?),
    })
}

/// Writes a change to an annotation.
pub fn write_annotation_change(mut b: annotation_change::Builder<'_>, change: &AnnotationChange) {
    match change {
        AnnotationChange::Set(a) => write_annotation(b.init_set(), a),
        AnnotationChange::Cleared { id, .. } => b.set_cleared(id.as_uuid().as_bytes()),
    }
}

/// A change to an annotation, as the client reads it: the annotation now, or the id of one
/// that is gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadChange {
    /// It is now this.
    Set(Annotation),
    /// It is gone.
    Cleared(AnnotationId),
}

/// Reads a change to an annotation.
///
/// # Errors
/// If any part of it is malformed.
pub fn read_annotation_change(r: annotation_change::Reader<'_>) -> Result<ReadChange> {
    Ok(match r.which()? {
        annotation_change::Which::Set(a) => ReadChange::Set(read_annotation(a?)?),
        annotation_change::Which::Cleared(id) => {
            ReadChange::Cleared(AnnotationId::from_uuid(uuid(id?)?))
        }
    })
}

/// A list length or index for Cap'n Proto. Lists are bounded by the frame limit, far below
/// `u32::MAX`, so the conversion cannot fail for anything that can be sent.
#[must_use]
pub fn len(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}
