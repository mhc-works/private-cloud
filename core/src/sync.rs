//! Items and their Revisions, and how devices exchange them (ADR 0002, 0008, 0016). Row-Level-Security limits every
//! query here to the Items of the User.

mod merge;

use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sqlx::types::Uuid;
use sqlx::{FromRow, Postgres, Transaction};
use tokio::sync::Mutex;
use utoipa::ToSchema;

use crate::database::{Database, DatabaseError};
use crate::session::{TIMESTAMP_FORMAT, VerifiedSession};
use merge::{Combined, ContentRules, Dispute, EncodedState, Place, Push, Shown, Side};

const MAXIMUM_CONTENT_BYTES: usize = 256 * 1024;
const MAXIMUM_IDENTIFIER_LENGTH: usize = 64;
const MAXIMUM_ITEMS_PER_PAGE: i64 = 100;
/// A page ends with the first Item that reaches this size.
const PAGE_CONTENT_BYTES: i64 = 1024 * 1024;
/// Of the open versions of an Item. Every push to the Item and every fetch of it reads all of them.
const MAXIMUM_CONFLICT_BYTES: i64 = 2 * 1024 * 1024;

/// One Revision after the other, for all Users. Otherwise the pushes of one User, which wait for each other in the
/// database, could take every connection, and simultaneous merges too much memory.
static STORING: Mutex<()> = Mutex::const_new(());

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
    /// The complete state of the Item, at most 256 KB, also if the Revision deletes the Item.
    ///
    /// Module `checklists`, type `checklist`, encoding `json`:
    /// `{"title": "Trip", "entries": [{"id": "<unique in the Item>", "text": "Passport", "checked": {"value": false,
    /// "changed_at": 1767225600000}, "position": {"value": 1, "changed_at": 1767225600000}}]}`
    ///
    /// - `checked` and `position` are Volatile Fields. `changed_at` is the time at which the User made the change, as an
    ///   integer in milliseconds since the epoch. The Core replaces a time in the future with its own.
    /// - The order of `entries` and of the fields means nothing and can change.
    /// - The device keeps every field that it does not know, in the Item and in the entries. Numbers are 64-bit integers
    ///   or doubles.
    /// - Without an array `entries`, with two entries of the same `id`, with a Volatile Field of another form or with an
    ///   `id` or a name of a field over 64 bytes the Core cannot merge the content: two simultaneous changes are then a
    ///   Conflict of the whole Item.
    content: String,
    /// Whether this Revision deletes the Item.
    deleted: bool,
    /// The IDs of the Conflict versions on which the User decided. `content` has the result: the version that the Item
    /// shows, another one, or both, the second one as a new entry. The parent is the Revision with which the device
    /// fetched the versions. A version that is not named stays open. The Core ignores an ID that is not a version of
    /// this Item.
    #[serde(default)]
    resolves: HashSet<Uuid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "text", rename_all = "snake_case")]
pub enum PushOutcome {
    /// The Revision is the new state of the Item.
    Accepted,
    /// The Core combined the Revision with the state that it had, or corrected a time in the future. The device fetches
    /// the result.
    Merged,
    /// Like `merged`, but the User has to decide at one place or more. The device fetches the Conflicts.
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
    /// The Item has too many or too large open Conflicts. The User has to decide on some of them first.
    TooManyConflicts,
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
    /// Names the state of the data in the Core. A restore of a Backup changes it. If it differs from the one that the
    /// device remembers, the device does the same as with `reload_required`.
    data_state: Uuid,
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
    /// The Revision of a device that the Core merged into `parent_id`; `null` without a merge.
    #[schema(required)]
    merged_parent_id: Option<Uuid>,
    encoding: String,
    content: String,
    deleted: bool,
    /// When the Core received or made it.
    #[schema(format = DateTime)]
    created_at: String,
}

/// A place at which the User decides between what the current Revision has there and the other versions.
#[derive(Serialize, ToSchema)]
pub struct Conflict {
    /// The entry of the place; `null` for a field of the Item and for the whole Item.
    #[schema(required)]
    entry_id: Option<String>,
    /// The field of the place; `null` for the whole entry and for the whole Item.
    #[schema(required)]
    field: Option<String>,
    /// What the current Revision does not show, at least one, in the order in which the Core received them.
    versions: Vec<ConflictVersion>,
}

#[derive(Serialize, ToSchema, FromRow)]
pub struct ConflictVersion {
    /// For `resolves`.
    id: Uuid,
    /// The format of `content`.
    encoding: String,
    /// The JSON value of the field, or the complete content for the whole Item; `null` if the version deletes the
    /// place.
    #[schema(required)]
    content: Option<String>,
    /// When the Core received the latest Revision with this version.
    #[schema(format = DateTime)]
    created_at: String,
}

impl PushedRevision {
    fn encoded_state(&self) -> EncodedState<'_> {
        EncodedState {
            encoding: &self.encoding,
            content: &self.content,
            deleted: self.deleted,
        }
    }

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
    let _guard = STORING.lock().await;
    let mut transaction = database.begin_for_user(session.user_id()).await?;
    // First, because its lock lets the changes of a User happen one after the other.
    let change_number = next_change_number(&mut transaction, session).await?;

    if let Some(item_id) = item_of_revision(&mut transaction, pushed.id).await? {
        if item_id != pushed.item_id {
            return Ok(Err(Rejection::IdTaken));
        }
        // The device missed the answer. Without an outcome it is the ID of a Revision that the Core made.
        let outcome: Option<PushOutcome> =
            sqlx::query_scalar("SELECT outcome FROM core.revisions WHERE id = $1")
                .bind(pushed.id)
                .fetch_one(&mut *transaction)
                .await?;
        return Ok(outcome.ok_or(Rejection::IdTaken));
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

    let parent = stored_state(&mut transaction, pushed.parent_id).await?;
    let current = stored_state(&mut transaction, current_revision_id).await?;
    let versions = conflict_versions(&mut transaction, pushed).await?;
    let changes = ItemChanges::by(pushed, parent, current, current_revision_id, &versions);

    // An ID that another User already uses is invisible here, so only the insert finds it.
    if current_revision_id.is_none()
        && !insert_item(&mut transaction, session, pushed, change_number).await?
        || !insert_revision(&mut transaction, session, pushed, &changes).await?
    {
        return Ok(Err(Rejection::IdTaken));
    }
    let new_revision_id = match &changes.shown {
        Shown::Current => None,
        Shown::Pushed => Some(pushed.id),
        Shown::Merged { content, deleted } => Some(
            sqlx::query_scalar(
                "INSERT INTO core.revisions
                   (item_id, parent_id, merged_parent_id, encoding, content, deleted, merged, author_id)
                 VALUES ($1, $2, $3, $4, $5, $6, true, $7) RETURNING id",
            )
            .bind(pushed.item_id)
            .bind(current_revision_id.unwrap_or(pushed.id))
            .bind(current_revision_id.map(|_| pushed.id))
            .bind(&pushed.encoding)
            .bind(content)
            .bind(deleted)
            .bind(session.user_id().0)
            .fetch_one(&mut *transaction)
            .await?,
        ),
    };
    sqlx::query(
        "UPDATE core.items SET current_revision_id = coalesce($2, current_revision_id), change_number = $3
          WHERE id = $1",
    )
    .bind(pushed.item_id)
    .bind(new_revision_id)
    .bind(change_number)
    .execute(&mut *transaction)
    .await?;
    if changes.drops_current {
        sqlx::query("UPDATE core.revisions SET merged = false WHERE id = $1")
            .bind(current_revision_id)
            .execute(&mut *transaction)
            .await?;
    }
    update_conflicts(&mut transaction, pushed, current_revision_id, &changes).await?;
    if !changes.new_versions.is_empty()
        && conflict_bytes(&mut transaction, pushed.item_id).await? > MAXIMUM_CONFLICT_BYTES
    {
        return Ok(Err(Rejection::TooManyConflicts));
    }
    transaction.commit().await?;
    Ok(Ok(changes.outcome))
}

/// What a pushed Revision changes at its Item.
struct ItemChanges {
    outcome: PushOutcome,
    is_merged: bool,
    drops_current: bool,
    shown: Shown,
    closed_version_ids: Vec<Uuid>,
    new_versions: Vec<Dispute>,
}

impl ItemChanges {
    fn by(
        pushed: &PushedRevision,
        parent: Option<StoredState>,
        current: Option<StoredState>,
        current_revision_id: Option<Uuid>,
        versions: &[StoredVersion],
    ) -> Self {
        let rules = ContentRules::of(&pushed.module, &pushed.item_type);
        let read = |state| rules?.read(state);
        let pushed_state = read(pushed.encoded_state());
        let parent_is_current = pushed.parent_id == current_revision_id;

        // A successor replaces what its parent has at a place.
        let is_replaced = |version: &StoredVersion| {
            Some(version.revision_id) == pushed.parent_id
                && if version.place == Place::WHOLE_ITEM {
                    !version.is_merged || !pushed.deleted
                } else {
                    pushed_state
                        .as_ref()
                        .is_some_and(|state| state.content_at(&version.place) != version.content)
                }
        };
        // The same version from another device has its own row, but the User sees it only once.
        let decided_open: HashSet<_> = versions
            .iter()
            .filter(|version| !version.is_resolved && pushed.resolves.contains(&version.id))
            .map(StoredVersion::shown_to_user)
            .collect();
        let is_decided = |version: &StoredVersion| {
            pushed.resolves.contains(&version.id)
                || !version.is_resolved && decided_open.contains(&version.shown_to_user())
        };
        let places = |filter: &dyn Fn(&StoredVersion) -> bool| {
            let versions = versions.iter().filter(|version| filter(version));
            versions.map(|version| version.place.clone()).collect()
        };

        let Combined {
            shown,
            drops_current,
            disputes,
        } = Push {
            rules,
            parent: parent
                .as_ref()
                .filter(|parent| parent.merged)
                .map(StoredState::encoded_state),
            current: current.as_ref().map(StoredState::encoded_state),
            pushed: pushed.encoded_state(),
            parent_is_current,
            open: places(&|version| {
                !version.is_resolved && !is_decided(version) && !is_replaced(version)
            }),
            decided: places(&is_decided),
            already_decided: places(&|version| {
                !parent_is_current && version.is_resolved && is_decided(version)
            }),
            other_content_was_chosen: versions.iter().any(|version| {
                version.is_resolved
                    && is_decided(version)
                    && version.place == Place::WHOLE_ITEM
                    && !version.is_deletion
            }) && !parent_is_current,
            received_at: milliseconds_since_epoch(),
        }
        .combine();

        let merged_state = match &shown {
            Shown::Merged { content, .. } => read(EncodedState {
                content,
                ..pushed.encoded_state()
            }),
            _ => None,
        };
        let shown_state = match &shown {
            Shown::Current => None,
            Shown::Pushed => pushed_state.as_ref(),
            Shown::Merged { .. } => merged_state.as_ref(),
        };
        let is_shown = |version: &StoredVersion| {
            version.place != Place::WHOLE_ITEM
                && shown_state
                    .is_some_and(|state| state.content_at(&version.place) == version.content)
        };
        let (closed, open): (Vec<_>, Vec<_>) = versions
            .iter()
            .filter(|version| !version.is_resolved)
            .partition(|version| is_decided(version) || is_replaced(version) || is_shown(version));
        let outcome = match shown {
            _ if !disputes.is_empty() => PushOutcome::Conflict,
            Shown::Pushed => PushOutcome::Accepted,
            _ => PushOutcome::Merged,
        };
        let open: HashSet<_> = open
            .into_iter()
            .filter(|version| version.encoding == pushed.encoding)
            .map(|version| (version.revision_id, &version.place, &version.content))
            .collect();
        let is_open = |dispute: &Dispute| {
            let revision_ids = match dispute.hidden_side {
                Side::Current => [current_revision_id, None],
                Side::Pushed => [Some(pushed.id), pushed.parent_id],
            };
            revision_ids
                .into_iter()
                .flatten()
                .any(|id| open.contains(&(id, &dispute.place, &dispute.hidden_content)))
        };
        let current = current.as_ref().map(StoredState::encoded_state);
        Self {
            outcome,
            is_merged: !matches!(shown, Shown::Current) || current == Some(pushed.encoded_state()),
            drops_current,
            shown,
            closed_version_ids: closed.into_iter().map(|version| version.id).collect(),
            new_versions: disputes
                .into_iter()
                .filter(|dispute| !is_open(dispute))
                .collect(),
        }
    }
}

fn milliseconds_since_epoch() -> i64 {
    let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
    since_epoch.map_or(0, |duration| {
        i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
    })
}

#[derive(FromRow)]
struct StoredState {
    encoding: String,
    content: String,
    deleted: bool,
    merged: bool,
}

impl StoredState {
    fn encoded_state(&self) -> EncodedState<'_> {
        EncodedState {
            encoding: &self.encoding,
            content: &self.content,
            deleted: self.deleted,
        }
    }
}

async fn stored_state(
    transaction: &mut Transaction<'static, Postgres>,
    revision_id: Option<Uuid>,
) -> Result<Option<StoredState>, DatabaseError> {
    Ok(sqlx::query_as(
        "SELECT encoding, content, deleted, merged FROM core.revisions WHERE id = $1",
    )
    .bind(revision_id)
    .fetch_optional(&mut **transaction)
    .await?)
}

#[derive(FromRow)]
struct StoredVersion {
    id: Uuid,
    #[sqlx(flatten)]
    place: Place,
    encoding: String,
    /// `None` also if the User has decided: nothing needs it any more, and a push can name every old version.
    content: Option<String>,
    is_deletion: bool,
    revision_id: Uuid,
    is_resolved: bool,
    /// Of its Revision.
    is_merged: bool,
}

impl StoredVersion {
    /// What makes a version different from others for the User.
    fn shown_to_user(&self) -> (&Place, &str, &Option<String>) {
        (&self.place, &self.encoding, &self.content)
    }
}

/// The open ones, and the ones on which the User decided.
async fn conflict_versions(
    transaction: &mut Transaction<'static, Postgres>,
    pushed: &PushedRevision,
) -> Result<Vec<StoredVersion>, DatabaseError> {
    let decided: Vec<Uuid> = pushed.resolves.iter().copied().collect();
    Ok(sqlx::query_as(
        "SELECT versions.id, entry_id, field, encoding, revision_id,
                CASE WHEN resolved_by_revision_id IS NULL THEN versions.content END AS content,
                versions.content IS NULL AS is_deletion,
                resolved_by_revision_id IS NOT NULL AS is_resolved,
                merged AS is_merged
           FROM core.conflict_versions AS versions JOIN core.revisions ON revisions.id = revision_id
          WHERE versions.item_id = $1 AND (resolved_by_revision_id IS NULL OR versions.id = ANY($2))",
    )
    .bind(pushed.item_id)
    .bind(decided)
    .fetch_all(&mut **transaction)
    .await?)
}

async fn update_conflicts(
    transaction: &mut Transaction<'static, Postgres>,
    pushed: &PushedRevision,
    current_revision_id: Option<Uuid>,
    changes: &ItemChanges,
) -> Result<(), DatabaseError> {
    sqlx::query(
        "UPDATE core.conflict_versions SET resolved_by_revision_id = $2 WHERE id = ANY($1)",
    )
    .bind(&changes.closed_version_ids)
    .bind(pushed.id)
    .execute(&mut **transaction)
    .await?;
    // The pushed Revision still has what its parent has at these places.
    if !matches!(changes.shown, Shown::Current) {
        sqlx::query(
            "UPDATE core.conflict_versions SET revision_id = $1
              WHERE item_id = $2 AND revision_id = $3 AND resolved_by_revision_id IS NULL",
        )
        .bind(pushed.id)
        .bind(pushed.item_id)
        .bind(pushed.parent_id)
        .execute(&mut **transaction)
        .await?;
    }
    let versions = || changes.new_versions.iter();
    let entry_ids: Vec<_> = versions()
        .map(|version| version.place.entry_id.as_deref())
        .collect();
    let fields: Vec<_> = versions()
        .map(|version| version.place.field.as_deref())
        .collect();
    let contents: Vec<_> = versions()
        .map(|version| version.hidden_content.as_deref())
        .collect();
    let revision_ids: Vec<_> = versions()
        .map(|version| match version.hidden_side {
            Side::Current => current_revision_id,
            Side::Pushed => Some(pushed.id),
        })
        .collect();
    sqlx::query(
        "INSERT INTO core.conflict_versions (item_id, entry_id, field, content, revision_id)
         SELECT $1, * FROM unnest($2::text[], $3::text[], $4::text[], $5::uuid[])",
    )
    .bind(pushed.item_id)
    .bind(entry_ids)
    .bind(fields)
    .bind(contents)
    .bind(revision_ids)
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn conflict_bytes(
    transaction: &mut Transaction<'static, Postgres>,
    item_id: Uuid,
) -> Result<i64, DatabaseError> {
    Ok(sqlx::query_scalar(
        "SELECT coalesce(sum(bytes), 0) FROM core.conflict_versions
          WHERE item_id = $1 AND resolved_by_revision_id IS NULL",
    )
    .bind(item_id)
    .fetch_one(&mut **transaction)
    .await?)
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
    changes: &ItemChanges,
) -> Result<bool, DatabaseError> {
    let inserted = sqlx::query(
        "INSERT INTO core.revisions (id, item_id, parent_id, encoding, content, deleted, outcome, merged, author_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) ON CONFLICT (id) DO NOTHING",
    )
    .bind(pushed.id)
    .bind(pushed.item_id)
    .bind(pushed.parent_id)
    .bind(&pushed.encoding)
    .bind(&pushed.content)
    .bind(pushed.deleted)
    .bind(changes.outcome)
    .bind(changes.is_merged)
    .bind(session.user_id().0)
    .execute(&mut **transaction)
    .await?;
    Ok(inserted.rows_affected() > 0)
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
    #[sqlx(flatten)]
    place: Place,
    #[sqlx(flatten)]
    version: ConflictVersion,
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
    let data_state = sqlx::query_scalar("SELECT id FROM core.data_state")
        .fetch_one(&mut *transaction)
        .await?;
    if since > last_change.unwrap_or(0) {
        return Ok(Changes {
            data_state,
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
                    SELECT sum(conflict_versions.bytes) FROM core.conflict_versions
                     WHERE item_id = changed.id AND resolved_by_revision_id IS NULL), 0) AS bytes
             FROM changed JOIN core.revisions ON revisions.id = changed.current_revision_id
         ), page AS (
           SELECT *, sum(bytes) OVER (ORDER BY change_number) - bytes AS bytes_before FROM sized
         )
         SELECT page.id AS item_id, module, item_type, change_number, revisions.id, parent_id, merged_parent_id,
                encoding, content, deleted, to_char(created_at AT TIME ZONE 'UTC', $4) AS created_at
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
        data_state,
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
        "SELECT conflict_versions.item_id, entry_id, field, conflict_versions.id, encoding, conflict_versions.content,
                to_char(created_at AT TIME ZONE 'UTC', $2) AS created_at
           FROM core.conflict_versions JOIN core.revisions ON revisions.id = conflict_versions.revision_id
          WHERE conflict_versions.item_id = ANY($1) AND resolved_by_revision_id IS NULL
          ORDER BY conflict_versions.item_id, entry_id, field, position",
    )
    .bind(item_ids)
    .bind(TIMESTAMP_FORMAT)
    .fetch_all(&mut **transaction)
    .await?;
    let mut conflicts: HashMap<Uuid, Vec<Conflict>> = HashMap::new();
    for ConflictVersionRow {
        item_id,
        place: Place { entry_id, field },
        version,
    } in rows
    {
        let of_item = conflicts.entry(item_id).or_default();
        match of_item.last_mut() {
            Some(conflict) if (&conflict.entry_id, &conflict.field) == (&entry_id, &field) => {
                // Devices can send the same version. The User sees it once.
                let is_same = |other: &ConflictVersion| {
                    (&other.encoding, &other.content) == (&version.encoding, &version.content)
                };
                if !conflict.versions.iter().any(is_same) {
                    conflict.versions.push(version);
                }
            }
            _ => of_item.push(Conflict {
                entry_id,
                field,
                versions: vec![version],
            }),
        }
    }
    Ok(conflicts)
}
