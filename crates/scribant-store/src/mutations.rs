//! Mutations: client changes sent in batches, each with its own id, applied all or nothing
//! (spec 5.7, decision 0010).
//!
//! A batch runs in one write. If every mutation commits, the batch commits and each result is
//! kept for [`RESULT_DAYS`] days, so a client that resends a batch after a lost reply gets the
//! same results back instead of applying anything twice. If one mutation is refused, nothing in
//! the batch is applied: the refused mutation's result is kept, and the others are reported as
//! not applied, blocked by it, and are not kept, so the client may fix and resend them.

use std::collections::{HashMap, HashSet};

use scribant_model::{
    AnnotationId, GrantId, MutationId, Object, ObjectId, PrincipalId, RoleName, TypeName,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sqlx::Row;
use time::OffsetDateTime;

use crate::Store;
use crate::context::PermissionContext;
use crate::error::{Result, StoreError};
use crate::objects::{NewObject, fetch};
use crate::write::Write;

/// The most mutations one batch may hold (spec 5.7).
pub const MAX_BATCH: usize = 100;

/// How long a mutation's result is kept for resends (spec 5.7).
pub const RESULT_DAYS: u32 = 7;

/// One change a client asks for.
#[derive(Debug, Clone)]
pub struct Mutation {
    /// Chosen by the client; resending the same id returns the same result.
    pub id: MutationId,
    /// What to do.
    pub op: Operation,
}

/// The changes a mutation can make. Each one that changes an object names the version it was
/// based on; it conflicts only if a property it changes has changed since (decision 0010).
#[derive(Debug, Clone)]
pub enum Operation {
    /// Create an object. Its id must be given, chosen by the client (decision 0010).
    Create(NewObject),
    /// Change fields of an object's body. A null value removes the field.
    Update {
        /// The object.
        object: ObjectId,
        /// The version the change was based on.
        base: u64,
        /// The fields to change.
        patch: Map<String, Value>,
    },
    /// Move an object and its subtree.
    Move {
        /// The object.
        object: ObjectId,
        /// The version the change was based on.
        base: u64,
        /// The new parent.
        parent: ObjectId,
    },
    /// Move an object and its subtree to the trash.
    Trash {
        /// The object.
        object: ObjectId,
        /// The version the change was based on.
        base: u64,
    },
    /// Bring a trashed object back.
    Restore {
        /// The object.
        object: ObjectId,
        /// The version the change was based on.
        base: u64,
    },
    /// Move an object to another lifecycle state.
    Transition {
        /// The object.
        object: ObjectId,
        /// The version the change was based on.
        base: u64,
        /// The state to move to.
        to: String,
    },
    /// Grant a role on an object.
    Grant {
        /// The object.
        object: ObjectId,
        /// Who gets it.
        principal: PrincipalId,
        /// The role.
        role: RoleName,
        /// When it ends, if it does.
        expires_at: Option<OffsetDateTime>,
        /// Why, for the audit log.
        reason: Option<String>,
    },
    /// Remove a grant.
    Revoke {
        /// The grant.
        grant: GrantId,
    },
    /// Switch whether a container inherits grants.
    SetInherits {
        /// The object.
        object: ObjectId,
        /// The version the change was based on.
        base: u64,
        /// Whether it inherits.
        inherits: bool,
        /// Whether what it inherits is capped at Commenter (decision 0052).
        capped: bool,
        /// When stopping, whether the inherited grants become its own.
        copy_inherited: bool,
    },
    /// Give an object a new owner.
    TransferOwner {
        /// The object.
        object: ObjectId,
        /// The version the change was based on.
        base: u64,
        /// The new owner.
        owner: PrincipalId,
    },
    /// Set the actor's annotation on an object (decision 0028). Annotations have no base
    /// version: the last one set wins.
    Annotate {
        /// The object.
        object: ObjectId,
        /// The kind.
        kind: TypeName,
        /// The key, empty for a kind without keys.
        key: String,
        /// The value.
        value: Value,
    },
    /// Clear an annotation on an object.
    ClearAnnotation {
        /// The object.
        object: ObjectId,
        /// The kind.
        kind: TypeName,
        /// The key, empty for a kind without keys.
        key: String,
        /// Whose: `None` for the actor's own, or the object's for a kind with one per object.
        holder: Option<PrincipalId>,
    },
}

/// What happened to one mutation.
#[derive(Debug, Clone, PartialEq)]
pub enum MutationResult {
    /// Applied.
    Committed {
        /// The object it changed.
        object: ObjectId,
        /// The object's version afterwards.
        version: u64,
        /// The sequence number of the event it made, or `None` if it changed nothing.
        seq: Option<u64>,
        /// The new grant, for [`Operation::Grant`].
        grant: Option<GrantId>,
        /// For [`Operation::Annotate`], the annotation and its version; for
        /// [`Operation::ClearAnnotation`], the annotation cleared, with version 0, if there was
        /// one.
        annotation: Option<(AnnotationId, u64)>,
    },
    /// Something it changes has changed since its base version.
    Conflict {
        /// The object.
        object: ObjectId,
        /// The object as it is now, if the actor can view it.
        current: Option<Box<Object>>,
    },
    /// The actor may not do this.
    Denied {
        /// The verb or action refused.
        verb: String,
    },
    /// The object or grant does not exist, or the actor cannot see it.
    NotFound,
    /// The mutation is not valid.
    Invalid {
        /// What is wrong.
        errors: Vec<String>,
    },
    /// Not applied, because another mutation in its batch was refused.
    NotApplied {
        /// The refused mutation.
        blocked_by: MutationId,
    },
}

impl MutationResult {
    /// Whether the mutation was applied.
    #[must_use]
    pub const fn is_committed(&self) -> bool {
        matches!(self, Self::Committed { .. })
    }
}

/// A result as kept in `mutation_results`. A conflict keeps only its object's id: the current
/// object is read again whenever the result is returned, as the actor may see it then.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kept {
    Committed {
        object: ObjectId,
        version: u64,
        seq: Option<u64>,
        grant: Option<GrantId>,
        #[serde(default)]
        annotation: Option<(AnnotationId, u64)>,
    },
    Conflict {
        object: ObjectId,
    },
    Denied {
        verb: String,
    },
    NotFound,
    Invalid {
        errors: Vec<String>,
    },
}

impl Kept {
    fn of(result: &MutationResult) -> Option<Self> {
        Some(match result {
            MutationResult::Committed {
                object,
                version,
                seq,
                grant,
                annotation,
            } => Self::Committed {
                object: *object,
                version: *version,
                seq: *seq,
                grant: *grant,
                annotation: *annotation,
            },
            MutationResult::Conflict { object, .. } => Self::Conflict { object: *object },
            MutationResult::Denied { verb } => Self::Denied { verb: verb.clone() },
            MutationResult::NotFound => Self::NotFound,
            MutationResult::Invalid { errors } => Self::Invalid {
                errors: errors.clone(),
            },
            MutationResult::NotApplied { .. } => return None,
        })
    }
}

/// The result for a refusal, or the error back if it is not a refusal but a failure.
fn refusal(error: StoreError) -> Result<MutationResult> {
    Ok(match error {
        StoreError::Conflict { id, current } => MutationResult::Conflict {
            object: id,
            current,
        },
        StoreError::Forbidden { action, .. } => MutationResult::Denied { verb: action },
        StoreError::NotFound(_) | StoreError::NoSuchGrant(_) => MutationResult::NotFound,
        StoreError::Body(errors) => MutationResult::Invalid {
            errors: errors.0.iter().map(ToString::to_string).collect(),
        },
        StoreError::Database(_)
        | StoreError::Migration(_)
        | StoreError::UnsafeRole(_)
        | StoreError::OrgNotFound
        | StoreError::UnknownActor(_)
        | StoreError::AuditNotInstalled(_)
        | StoreError::AuditExposed(_)
        | StoreError::Corrupt(_)
        | StoreError::BadBatch(_) => return Err(error),
        other => MutationResult::Invalid {
            errors: vec![other.to_string()],
        },
    })
}

impl Write {
    /// Applies one operation, and returns its committed result.
    async fn apply(&mut self, op: Operation) -> Result<MutationResult> {
        self.seq = None;
        let mut grant = None;
        let mut annotation = None;
        let object = match op {
            Operation::Create(new) => {
                if new.id.is_none() {
                    return Err(StoreError::MissingObjectId);
                }
                self.create(new).await?
            }
            Operation::Update {
                object,
                base,
                patch,
            } => self.update(object, base, &patch).await?,
            Operation::Move {
                object,
                base,
                parent,
            } => self.move_object(object, base, parent).await?,
            Operation::Trash { object, base } => self.trash(object, base).await?,
            Operation::Restore { object, base } => self.restore(object, base).await?,
            Operation::Transition { object, base, to } => {
                self.transition(object, base, &to).await?
            }
            Operation::Grant {
                object,
                principal,
                role,
                expires_at,
                reason,
            } => {
                let made = self
                    .grant(object, principal, &role, expires_at, reason.as_deref())
                    .await?;
                grant = Some(made.id);
                fetch(&mut self.tx, object).await?
            }
            Operation::Revoke { grant } => self.revoke(grant).await?,
            Operation::SetInherits {
                object,
                base,
                inherits,
                capped,
                copy_inherited,
            } => {
                self.set_inherits(object, base, inherits, capped, copy_inherited)
                    .await?
            }
            Operation::TransferOwner {
                object,
                base,
                owner,
            } => self.transfer_owner(object, base, owner).await?,
            Operation::Annotate {
                object,
                kind,
                key,
                value,
            } => {
                let (object, set) = self.annotate(object, &kind, &key, &value).await?;
                annotation = Some((set.id, set.version));
                object
            }
            Operation::ClearAnnotation {
                object,
                kind,
                key,
                holder,
            } => {
                let (object, cleared) = self.clear_annotation(object, &kind, &key, holder).await?;
                annotation = cleared.map(|id| (id, 0));
                object
            }
        };
        Ok(MutationResult::Committed {
            object: object.id,
            version: object.version,
            seq: self.seq,
            grant,
            annotation,
        })
    }

    /// The kept results of any of `ids`, with the actor each was kept for.
    async fn kept(
        &mut self,
        ids: &[MutationId],
    ) -> Result<HashMap<MutationId, (PrincipalId, Kept)>> {
        let uuids: Vec<uuid::Uuid> = ids.iter().map(MutationId::as_uuid).collect();
        let rows = sqlx::query(
            "SELECT mutation_id, actor, result FROM mutation_results \
             WHERE mutation_id = ANY($1) AND at > $3 - make_interval(days => $2)",
        )
        .bind(&uuids)
        .bind(i32::try_from(RESULT_DAYS).unwrap_or(i32::MAX))
        .bind(self.now)
        .fetch_all(&mut *self.tx)
        .await?;
        rows.iter()
            .map(|row| {
                let id = MutationId::from_uuid(row.try_get("mutation_id")?);
                let actor = PrincipalId::from_uuid(row.try_get("actor")?);
                let kept: Kept = serde_json::from_value(row.try_get("result")?)
                    .map_err(|e| StoreError::Corrupt(format!("mutation result: {e}")))?;
                Ok((id, (actor, kept)))
            })
            .collect()
    }
}

/// Keeps results, replacing any older than [`RESULT_DAYS`] for the same id.
async fn keep(
    tx: &mut sqlx::Transaction<'static, sqlx::Postgres>,
    ctx: &PermissionContext,
    now: OffsetDateTime,
    results: &[(MutationId, &MutationResult)],
) -> Result<()> {
    for (id, result) in results {
        let Some(kept) = Kept::of(result) else {
            continue;
        };
        let value = serde_json::to_value(&kept)
            .map_err(|e| StoreError::Corrupt(format!("mutation result: {e}")))?;
        sqlx::query(
            "INSERT INTO mutation_results (org_id, mutation_id, actor, at, result) \
             VALUES ($1, $2, $3, $5, $4) \
             ON CONFLICT (org_id, mutation_id) DO UPDATE SET actor = $3, at = $5, result = $4",
        )
        .bind(ctx.org().as_uuid())
        .bind(id.as_uuid())
        .bind(ctx.actor().as_uuid())
        .bind(value)
        .bind(now)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

impl Store {
    /// Applies a batch of mutations, all or nothing, and returns one result for each, in order
    /// (spec 5.7). A mutation sent again with the same id, within [`RESULT_DAYS`] days, is not
    /// applied again: its kept result is returned.
    ///
    /// # Errors
    /// If the batch holds more than [`MAX_BATCH`] mutations or the same id twice, or the store
    /// fails. Refusals of single mutations are results, not errors.
    #[tracing::instrument(skip(self, batch), fields(org = %ctx.org(), size = batch.len()))]
    pub async fn mutate(
        &self,
        ctx: &PermissionContext,
        batch: Vec<Mutation>,
    ) -> Result<Vec<MutationResult>> {
        if batch.len() > MAX_BATCH {
            return Err(StoreError::BadBatch(format!(
                "a batch holds at most {MAX_BATCH} mutations"
            )));
        }
        let ids: Vec<MutationId> = batch.iter().map(|m| m.id).collect();
        if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
            return Err(StoreError::BadBatch(
                "a batch holds each mutation id once".to_owned(),
            ));
        }
        if batch.is_empty() {
            return Ok(Vec::new());
        }
        let mut write = self.write(ctx).await?;
        let kept = write.kept(&ids).await?;
        let mut results: Vec<Option<MutationResult>> = vec![None; batch.len()];
        // The mutation that was refused, and whether its result is new and must be kept.
        let mut refused: Option<(usize, bool)> = None;
        for (i, mutation) in batch.into_iter().enumerate() {
            if let Some((actor, earlier)) = kept.get(&mutation.id) {
                let result = if *actor == ctx.actor() {
                    earlier_result(earlier)
                } else {
                    // Ids are random, so this is a client bug or a probe; say nothing more.
                    MutationResult::Invalid {
                        errors: vec!["this mutation id has already been used".to_owned()],
                    }
                };
                let committed = result.is_committed();
                results[i] = Some(result);
                if !committed {
                    refused = Some((i, false));
                    break;
                }
                continue;
            }
            match write.apply(mutation.op).await {
                Ok(result) => results[i] = Some(result),
                Err(error) => {
                    results[i] = Some(refusal(error)?);
                    refused = Some((i, true));
                    break;
                }
            }
        }

        if let Some((at, keep_it)) = refused {
            // Undo the batch, then keep the refusal on its own.
            drop(write);
            let blocked_by = ids[at];
            if keep_it && let Some(result) = &results[at] {
                let mut tx = self.begin(ctx.org()).await?;
                keep(&mut tx, ctx, self.now(), &[(blocked_by, result)]).await?;
                tx.commit().await?;
            }
            for (i, slot) in results.iter_mut().enumerate() {
                if i == at {
                    continue;
                }
                // Results kept from an earlier send still stand; nothing else was applied.
                *slot = match kept.get(&ids[i]) {
                    Some((actor, earlier)) if *actor == ctx.actor() => {
                        Some(earlier_result(earlier))
                    }
                    _ => Some(MutationResult::NotApplied { blocked_by }),
                };
            }
        } else {
            let new: Vec<(MutationId, &MutationResult)> = ids
                .iter()
                .zip(&results)
                .filter(|(id, _)| !kept.contains_key(id))
                .filter_map(|(id, r)| r.as_ref().map(|r| (*id, r)))
                .collect();
            keep(&mut write.tx, ctx, write.now, &new).await?;
            write.commit().await?;
        }

        let mut out = Vec::with_capacity(results.len());
        for result in results {
            let result = result.ok_or_else(|| StoreError::Corrupt("missing result".into()))?;
            out.push(self.with_current(ctx, result).await?);
        }
        Ok(out)
    }

    /// Fills in a conflict's current object as the actor sees it now, after the batch's own
    /// changes have been undone.
    async fn with_current(
        &self,
        ctx: &PermissionContext,
        result: MutationResult,
    ) -> Result<MutationResult> {
        let MutationResult::Conflict { object, .. } = result else {
            return Ok(result);
        };
        let current = match self.get(ctx, object).await {
            Ok(current) => Some(Box::new(current)),
            Err(StoreError::NotFound(_)) => None,
            Err(e) => return Err(e),
        };
        Ok(MutationResult::Conflict { object, current })
    }
}

fn earlier_result(kept: &Kept) -> MutationResult {
    // `Kept` is small; rebuilding it keeps the map borrowable for the second pass.
    match kept {
        Kept::Committed {
            object,
            version,
            seq,
            grant,
            annotation,
        } => MutationResult::Committed {
            object: *object,
            version: *version,
            seq: *seq,
            grant: *grant,
            annotation: *annotation,
        },
        Kept::Conflict { object } => MutationResult::Conflict {
            object: *object,
            current: None,
        },
        Kept::Denied { verb } => MutationResult::Denied { verb: verb.clone() },
        Kept::NotFound => MutationResult::NotFound,
        Kept::Invalid { errors } => MutationResult::Invalid {
            errors: errors.clone(),
        },
    }
}
