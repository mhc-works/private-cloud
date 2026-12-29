//! Items and their Revisions, and how devices exchange them (ADR 0002, 0008, 0016). Row-Level-Security limits every
//! query here to the Items of the User.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sqlx::types::Uuid;
use sqlx::{FromRow, Postgres, Transaction};
use utoipa::ToSchema;

use crate::database::{Database, DatabaseError};
use crate::session::{TIMESTAMP_FORMAT, VerifiedSession};

const MAXIMUM_CONTENT_BYTES: usize = 256 * 1024;
const MAXIMUM_IDENTIFIER_LENGTH: usize = 64;
const MAXIMUM_ITEMS_PER_PAGE: i64 = 100;
/// A page ends with the first Item that reaches this size.
const PAGE_CONTENT_BYTES: i64 = 1024 * 1024;

/// A Revision as a device sends it.
#[derive(Deserialize, ToSchema)] // no `Debug`: it carries content
pub struct PushedRevision {
    /// Chosen by the device. Sending the same Revision again changes nothing.
    id: Uuid,
    /// Chosen by the device that creates the Item.
    item_id: Uuid,
    /// Lower-case letters, digits, `_`, `-`, `.` and `/`, like `item_type` and `encoding`.
    #[schema(max_length = 64)]
    module: String,
    #[schema(max_length = 64)]
    item_type: String,
    /// The Revision on which the device made the change; `null` for a new Item.
    parent_id: Option<Uuid>,
    /// Names the format of `content`. The Core also keeps content in a format that it does not know.
    #[schema(max_length = 64)]
    encoding: String,
    /// The complete state of the Item, at most 256 KB.
    content: String,
    /// Whether this Revision deletes the Item.
    deleted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PushOutcome {
    /// The Revision is the new state of the Item.
    Accepted,
    /// Another device changed the Item first. The Core keeps both versions in a Conflict.
    Conflict,
    /// The Core did not store the Revision; `rejection` says why.
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    /// A name has forbidden characters, the content has a NUL character, or the Item has another Module or type.
    Invalid,
    /// The content is larger than 256 KB.
    TooLarge,
    /// The Core does not have the parent, for example after a restore.
    UnknownParent,
    /// The ID already belongs to something else.
    IdTaken,
}

#[derive(Serialize, ToSchema)]
pub struct PushResult {
    revision_id: Uuid,
    outcome: PushOutcome,
    /// `null` unless the outcome is `rejected`.
    #[schema(required)]
    rejection: Option<Rejection>,
}

#[derive(Serialize, ToSchema)]
pub struct Changes {
    /// `since` is higher than every number in the Core, for example after a restore. The device must fetch everything
    /// again from 0 and then send what the Core lacks.
    reload_required: bool,
    /// Every Item once, in its current state.
    items: Vec<ChangedItem>,
    /// The `since` of the next request.
    last_change: i64,
    /// More changes wait after `last_change`.
    has_more: bool,
}

#[derive(Serialize, ToSchema)]
pub struct ChangedItem {
    id: Uuid,
    module: String,
    item_type: String,
    revision: Revision,
    /// The open Conflicts.
    conflicts: Vec<Conflict>,
}

#[derive(Serialize, ToSchema, FromRow)]
pub struct Revision {
    id: Uuid,
    /// `null` for the first Revision of the Item.
    #[schema(required)]
    parent_id: Option<Uuid>,
    encoding: String,
    content: String,
    deleted: bool,
    /// When the Core received it.
    #[schema(format = DateTime)]
    created_at: String,
}

/// Versions of the whole Item between which the User decides.
#[derive(Serialize, ToSchema)]
pub struct Conflict {
    id: Uuid,
    /// At least two, in the order in which the Core received them.
    versions: Vec<Revision>,
}

impl PushedRevision {
    /// What the Core can refuse without the database. A constraint of the database must never refuse a content: Postgres
    /// would write the whole row into its log.
    fn check(&self) -> Result<(), Rejection> {
        if self.content.len() > MAXIMUM_CONTENT_BYTES {
            return Err(Rejection::TooLarge);
        }
        let identifiers = [&self.module, &self.item_type, &self.encoding];
        if self.content.contains('\0') || !identifiers.into_iter().all(|text| is_identifier(text)) {
            return Err(Rejection::Invalid);
        }
        Ok(())
    }
}

fn is_identifier(text: &str) -> bool {
    (1..=MAXIMUM_IDENTIFIER_LENGTH).contains(&text.len())
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"_-./".contains(&byte)
        })
}

/// Stores the Revisions one after the other, each in its own transaction. If the database fails in between, the device
/// sends all of them again.
pub async fn push(
    database: &Database,
    session: VerifiedSession,
    revisions: &[PushedRevision],
) -> Result<Vec<PushResult>, DatabaseError> {
    let mut results = Vec::with_capacity(revisions.len());
    for revision in revisions {
        let (outcome, rejection) = match store(database, session, revision).await? {
            Ok(outcome) => (outcome, None),
            Err(rejection) => (PushOutcome::Rejected, Some(rejection)),
        };
        results.push(PushResult {
            revision_id: revision.id,
            outcome,
            rejection,
        });
    }
    Ok(results)
}

/// Every early return rolls the transaction back.
async fn store(
    database: &Database,
    session: VerifiedSession,
    pushed: &PushedRevision,
) -> Result<Result<PushOutcome, Rejection>, DatabaseError> {
    if let Err(rejection) = pushed.check() {
        return Ok(Err(rejection));
    }
    let mut transaction = database.begin_for_user(session.user_id()).await?;
    // First, because its lock lets the changes of a User happen one after the other.
    let change_number = next_change_number(&mut transaction, session).await?;

    if let Some(item_id) = item_of_revision(&mut transaction, pushed.id).await? {
        if item_id != pushed.item_id {
            return Ok(Err(Rejection::IdTaken));
        }
        return Ok(Ok(stored_outcome(&mut transaction, pushed.id).await?));
    }

    let item: Option<(String, String, Uuid)> = sqlx::query_as(
        "SELECT module, item_type, current_revision_id FROM core.items WHERE id = $1",
    )
    .bind(pushed.item_id)
    .fetch_optional(&mut *transaction)
    .await?;
    let current_revision_id = match item {
        Some((module, item_type, current_revision_id)) => {
            if (&module, &item_type) != (&pushed.module, &pushed.item_type) {
                return Ok(Err(Rejection::Invalid));
            }
            Some(current_revision_id)
        }
        None => None,
    };
    if let Some(parent_id) = pushed.parent_id
        && item_of_revision(&mut transaction, parent_id).await? != Some(pushed.item_id)
    {
        return Ok(Err(Rejection::UnknownParent));
    }

    // An ID that another User already uses is invisible here, so only the insert finds it.
    if current_revision_id.is_none()
        && !insert_item(&mut transaction, session, pushed, change_number).await?
        || !insert_revision(&mut transaction, session, pushed).await?
    {
        return Ok(Err(Rejection::IdTaken));
    }

    let outcome = match current_revision_id {
        Some(current_revision_id) if pushed.parent_id != Some(current_revision_id) => {
            add_to_conflict(&mut transaction, pushed, current_revision_id).await?;
            sqlx::query("UPDATE core.items SET change_number = $2 WHERE id = $1")
                .bind(pushed.item_id)
                .bind(change_number)
                .execute(&mut *transaction)
                .await?;
            PushOutcome::Conflict
        }
        _ => {
            replace_parent_in_conflict(&mut transaction, pushed).await?;
            sqlx::query(
                "UPDATE core.items SET current_revision_id = $2, change_number = $3 WHERE id = $1",
            )
            .bind(pushed.item_id)
            .bind(pushed.id)
            .bind(change_number)
            .execute(&mut *transaction)
            .await?;
            PushOutcome::Accepted
        }
    };
    transaction.commit().await?;
    Ok(Ok(outcome))
}

async fn next_change_number(
    transaction: &mut Transaction<'static, Postgres>,
    session: VerifiedSession,
) -> Result<i64, DatabaseError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO core.change_counters (user_id, last_change) VALUES ($1, 1)
         ON CONFLICT (user_id) DO UPDATE SET last_change = change_counters.last_change + 1
         RETURNING last_change",
    )
    .bind(session.user_id().0)
    .fetch_one(&mut **transaction)
    .await?)
}

async fn item_of_revision(
    transaction: &mut Transaction<'static, Postgres>,
    revision_id: Uuid,
) -> Result<Option<Uuid>, DatabaseError> {
    Ok(
        sqlx::query_scalar("SELECT item_id FROM core.revisions WHERE id = $1")
            .bind(revision_id)
            .fetch_optional(&mut **transaction)
            .await?,
    )
}

/// The outcome of a Revision that the Core already has: a device asks again if it missed the answer.
async fn stored_outcome(
    transaction: &mut Transaction<'static, Postgres>,
    revision_id: Uuid,
) -> Result<PushOutcome, DatabaseError> {
    let is_in_conflict: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM core.conflict_versions WHERE revision_id = $1)
            AND NOT EXISTS (SELECT FROM core.items WHERE current_revision_id = $1)",
    )
    .bind(revision_id)
    .fetch_one(&mut **transaction)
    .await?;
    Ok(if is_in_conflict {
        PushOutcome::Conflict
    } else {
        PushOutcome::Accepted
    })
}

/// `false` if the ID is taken.
async fn insert_item(
    transaction: &mut Transaction<'static, Postgres>,
    session: VerifiedSession,
    pushed: &PushedRevision,
    change_number: i64,
) -> Result<bool, DatabaseError> {
    let inserted = sqlx::query(
        "INSERT INTO core.items (id, owner_id, module, item_type, current_revision_id, change_number)
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (id) DO NOTHING",
    )
    .bind(pushed.item_id)
    .bind(session.user_id().0)
    .bind(&pushed.module)
    .bind(&pushed.item_type)
    .bind(pushed.id)
    .bind(change_number)
    .execute(&mut **transaction)
    .await?;
    Ok(inserted.rows_affected() > 0)
}

/// `false` if the ID is taken.
async fn insert_revision(
    transaction: &mut Transaction<'static, Postgres>,
    session: VerifiedSession,
    pushed: &PushedRevision,
) -> Result<bool, DatabaseError> {
    let inserted = sqlx::query(
        "INSERT INTO core.revisions (id, item_id, parent_id, encoding, content, deleted, author_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7) ON CONFLICT (id) DO NOTHING",
    )
    .bind(pushed.id)
    .bind(pushed.item_id)
    .bind(pushed.parent_id)
    .bind(&pushed.encoding)
    .bind(&pushed.content)
    .bind(pushed.deleted)
    .bind(session.user_id().0)
    .execute(&mut **transaction)
    .await?;
    Ok(inserted.rows_affected() > 0)
}

/// A Revision contains what its parent says, so it takes the place of the parent in an open Conflict.
async fn replace_parent_in_conflict(
    transaction: &mut Transaction<'static, Postgres>,
    pushed: &PushedRevision,
) -> Result<bool, DatabaseError> {
    let replaced =
        sqlx::query("UPDATE core.conflict_versions SET revision_id = $1 WHERE revision_id = $2")
            .bind(pushed.id)
            .bind(pushed.parent_id)
            .execute(&mut **transaction)
            .await?;
    Ok(replaced.rows_affected() > 0)
}

async fn add_to_conflict(
    transaction: &mut Transaction<'static, Postgres>,
    pushed: &PushedRevision,
    current_revision_id: Uuid,
) -> Result<(), DatabaseError> {
    if replace_parent_in_conflict(transaction, pushed).await? {
        return Ok(());
    }
    let open_conflict_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM core.conflicts WHERE item_id = $1")
            .bind(pushed.item_id)
            .fetch_optional(&mut **transaction)
            .await?;
    let conflict_id = match open_conflict_id {
        Some(conflict_id) => conflict_id,
        None => {
            let conflict_id =
                sqlx::query_scalar("INSERT INTO core.conflicts (item_id) VALUES ($1) RETURNING id")
                    .bind(pushed.item_id)
                    .fetch_one(&mut **transaction)
                    .await?;
            insert_conflict_version(transaction, conflict_id, current_revision_id).await?;
            conflict_id
        }
    };
    insert_conflict_version(transaction, conflict_id, pushed.id).await
}

async fn insert_conflict_version(
    transaction: &mut Transaction<'static, Postgres>,
    conflict_id: Uuid,
    revision_id: Uuid,
) -> Result<(), DatabaseError> {
    sqlx::query("INSERT INTO core.conflict_versions (conflict_id, revision_id) VALUES ($1, $2)")
        .bind(conflict_id)
        .bind(revision_id)
        .execute(&mut **transaction)
        .await?;
    Ok(())
}

#[derive(FromRow)]
struct ItemRow {
    item_id: Uuid,
    module: String,
    item_type: String,
    change_number: i64,
    #[sqlx(flatten)]
    revision: Revision,
}

#[derive(FromRow)]
struct ConflictVersionRow {
    item_id: Uuid,
    conflict_id: Uuid,
    #[sqlx(flatten)]
    revision: Revision,
}

/// A page of the Items that changed after the number `since`.
pub async fn changes(
    database: &Database,
    session: VerifiedSession,
    since: i64,
) -> Result<Changes, DatabaseError> {
    let mut transaction = database.begin_for_user(session.user_id()).await?;
    // The lock keeps the Items and their Conflicts in step while this transaction reads them.
    let last_change: Option<i64> =
        sqlx::query_scalar("SELECT last_change FROM core.change_counters FOR SHARE")
            .fetch_optional(&mut *transaction)
            .await?;
    if since > last_change.unwrap_or(0) {
        return Ok(Changes {
            reload_required: true,
            items: Vec::new(),
            last_change: 0,
            has_more: false,
        });
    }

    let rows: Vec<ItemRow> = sqlx::query_as(
        "WITH changed AS (
           SELECT * FROM core.items WHERE change_number > $1 ORDER BY change_number LIMIT $2
         ), sized AS (
           SELECT changed.*, octet_length(revisions.content) + coalesce((
                    SELECT sum(octet_length(versions.content))
                      FROM core.conflicts
                      JOIN core.conflict_versions ON conflict_versions.conflict_id = conflicts.id
                      JOIN core.revisions AS versions ON versions.id = conflict_versions.revision_id
                     WHERE conflicts.item_id = changed.id), 0) AS bytes
             FROM changed JOIN core.revisions ON revisions.id = changed.current_revision_id
         ), page AS (
           SELECT *, sum(bytes) OVER (ORDER BY change_number) - bytes AS bytes_before FROM sized
         )
         SELECT page.id AS item_id, module, item_type, change_number, revisions.id, parent_id, encoding, content,
                deleted, to_char(created_at AT TIME ZONE 'UTC', $4) AS created_at
           FROM page JOIN core.revisions ON revisions.id = page.current_revision_id
          WHERE bytes_before < $3
          ORDER BY change_number",
    )
    .bind(since)
    .bind(MAXIMUM_ITEMS_PER_PAGE)
    .bind(PAGE_CONTENT_BYTES)
    .bind(TIMESTAMP_FORMAT)
    .fetch_all(&mut *transaction)
    .await?;
    let last_change = rows.last().map_or(since, |row| row.change_number);
    let has_more =
        sqlx::query_scalar("SELECT EXISTS (SELECT FROM core.items WHERE change_number > $1)")
            .bind(last_change)
            .fetch_one(&mut *transaction)
            .await?;

    let item_ids: Vec<Uuid> = rows.iter().map(|row| row.item_id).collect();
    let mut conflicts = open_conflicts(&mut transaction, &item_ids).await?;
    Ok(Changes {
        reload_required: false,
        items: rows
            .into_iter()
            .map(|row| ChangedItem {
                id: row.item_id,
                module: row.module,
                item_type: row.item_type,
                revision: row.revision,
                conflicts: conflicts.remove(&row.item_id).unwrap_or_default(),
            })
            .collect(),
        last_change,
        has_more,
    })
}

async fn open_conflicts(
    transaction: &mut Transaction<'static, Postgres>,
    item_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Conflict>>, DatabaseError> {
    let rows: Vec<ConflictVersionRow> = sqlx::query_as(
        "SELECT conflicts.item_id, conflict_id, revisions.id, parent_id, encoding, content, deleted,
                to_char(created_at AT TIME ZONE 'UTC', $2) AS created_at
           FROM core.conflicts
           JOIN core.conflict_versions ON conflict_versions.conflict_id = conflicts.id
           JOIN core.revisions ON revisions.id = conflict_versions.revision_id
          WHERE conflicts.item_id = ANY($1)
          ORDER BY conflict_id, position",
    )
    .bind(item_ids)
    .bind(TIMESTAMP_FORMAT)
    .fetch_all(&mut **transaction)
    .await?;
    let mut conflicts: HashMap<Uuid, Vec<Conflict>> = HashMap::new();
    for row in rows {
        let of_item = conflicts.entry(row.item_id).or_default();
        match of_item.last_mut() {
            Some(conflict) if conflict.id == row.conflict_id => {
                conflict.versions.push(row.revision)
            }
            _ => of_item.push(Conflict {
                id: row.conflict_id,
                versions: vec![row.revision],
            }),
        }
    }
    Ok(conflicts)
}
