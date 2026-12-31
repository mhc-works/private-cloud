package mhc.privatecloud.logic

import androidx.room.immediateTransaction
import androidx.room.useWriterConnection
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import mhc.privatecloud.api.models.Changes
import mhc.privatecloud.api.models.Conflict
import mhc.privatecloud.api.models.PushOutcome
import mhc.privatecloud.api.models.PushResult
import mhc.privatecloud.api.models.PushedRevision
import mhc.privatecloud.api.models.Rejection
import java.util.UUID

/**
 * The Items on this device and the queue of the changes that the Core does not have yet. Every step is one transaction,
 * so the App can stop at any point without losing or doubling a change.
 *
 * The Sync names its Session with a fingerprint of the token. If the Items no longer belong to this Session, because the
 * User signed out in the meantime, a step does nothing and returns `null`.
 */
class LocalItems(private val database: ItemDatabase, internal val now: () -> Long = System::currentTimeMillis) {
    private val dao = database.items()

    /** How many Items wait for the Sync. */
    val waitingCount: Flow<Int> = dao.waitingCount()

    /** How many Items another address of the Core would delete. */
    val storedCount: Flow<Int> = dao.storedCount()

    /** Whether the Items belong to the User of the current Session. Until the Core has said so, nobody may see them. */
    fun areOpenIn(sessions: SessionStore): Flow<Boolean> =
        dao.ownerFlow()
            .map { it != null && it.sessionFingerprint == sessions.read()?.let(::fingerprint) }
            .distinctUntilChanged()
            .flowOn(Dispatchers.Default)

    internal fun listed(module: String, itemType: String): Flow<List<ListedItem>> = dao.listedItems(module, itemType)

    // --- Changes of the User ---

    /** Stores a new Item. Without an owner nothing is stored: the User just signed out. */
    internal suspend fun create(module: String, itemType: String, encoding: String, content: String): String? = transaction {
        if (dao.owner() == null) return@transaction null
        val id = UUID.randomUUID().toString()
        saveAndQueue(LocalItem(id, module, itemType, revisionId = null, encoding, content, deleted = false, editedAt = now()))
        id
    }

    /**
     * Changes the current state of an Item; `null` from [change] leaves it as it is. With [decidedVersionIds] the new state
     * is what the User decided on these Conflict versions, also if it is the old one.
     */
    internal suspend fun change(
        id: String,
        decidedVersionIds: Set<String> = emptySet(),
        change: (LocalItem, List<LocalConflictVersion>) -> LocalItem?,
    ) = transaction {
        val item = dao.item(id) ?: return@transaction
        val changed = change(item, dao.conflictVersionsOf(id)) ?: return@transaction
        if (changed == item && decidedVersionIds.isEmpty()) return@transaction
        saveAndQueue(changed.copy(editedAt = now()), decidedVersionIds)
        for (versionId in decidedVersionIds) dao.removeConflictVersion(versionId)
    }

    /** Changes that were never sent become one Revision. */
    private suspend fun saveAndQueue(item: LocalItem, decidedVersionIds: Set<String> = emptySet()) {
        dao.putItem(item)
        val last = dao.queueOf(item.id).lastOrNull()
        dao.putQueued(
            if (last == null || last.isSending) {
                item.asRevision(id = UUID.randomUUID().toString(), parentId = last?.id ?: item.revisionId, decidedVersionIds)
            } else {
                last.copy(
                    encoding = item.encoding,
                    content = item.content,
                    deleted = item.deleted,
                    resolves = joinIds(last.resolvedIds() + decidedVersionIds),
                )
            },
        )
    }

    // --- Owner ---

    /** Whether there are Items from this Core. Only then [claim] needs the state of its data. */
    internal suspend fun areFrom(address: CoreAddress): Boolean = dao.owner()?.coreAddress == address.text

    /**
     * Gives the Items to the User of a new Session. The Items of another User or another Core are deleted, unless the Core
     * may lack some of them: because they still wait for the Sync, or because the Core has lost data since then
     * ([dataState] is another one). Then nothing changes, and the result says what the User has to decide.
     *
     * If the Core has lost data of the same User, all Items wait for the Sync from now on, so a sign-out warns.
     */
    internal suspend fun claim(user: LocalOwner, dataState: String? = null): SyncResult.OtherUser? = transaction {
        val owner = dao.owner()
        if (owner != null && owner.userId == user.userId && owner.coreAddress == user.coreAddress) {
            val current = owner.copy(sessionFingerprint = user.sessionFingerprint, userName = user.userName)
            dao.putOwner(current)
            if (dataState != null && owner.dataState != null && dataState != owner.dataState) queueAllOf(current, dataState)
            return@transaction null
        }
        if (owner != null) {
            val isOtherState = owner.coreAddress == user.coreAddress && owner.dataState != dataState
            val count = dao.countAtRisk(includeSynced = isOtherState)
            if (count > 0) return@transaction SyncResult.OtherUser(count, user.takeIf { owner.canPassTo(it) })
        }
        deleteRows()
        dao.putOwner(user)
        null
    }

    /** The Core has no two Users with one name: the previous one is gone there, and [user] is the same person again. */
    private fun LocalOwner.canPassTo(user: LocalOwner) = coreAddress == user.coreAddress && userName != null && userName == user.userName

    /** After the User decided on [SyncResult.OtherUser]: the Items become those of [user], and the next Sync sends all of them. */
    suspend fun takeOver(user: LocalOwner) = transaction {
        if (dao.owner()?.canPassTo(user) == true) {
            queueAllOf(user, dataState = null)
        }
    }

    /** Deletes everything, also what waits for the Sync. */
    suspend fun deleteAll() = deleteIf { true }

    /** After a sign-out. The Items of a previous User stay if this Session never owned them. */
    internal suspend fun deleteAllOf(session: String) = deleteIf { it?.sessionFingerprint == session }

    /** After a change of the address: the Items belong to one Core. */
    suspend fun deleteUnlessFrom(address: CoreAddress) = deleteIf { it != null && it.coreAddress != address.text }

    private suspend fun deleteIf(isAffected: (LocalOwner?) -> Boolean) {
        val isDeleted = transaction { isAffected(dao.owner()).also { if (it) deleteRows() } }
        if (!isDeleted) return
        // The rows are gone; this also removes their remains from the files.
        database.useWriterConnection { connection ->
            for (statement in listOf("VACUUM", "PRAGMA wal_checkpoint(TRUNCATE)")) connection.usePrepared(statement) { it.step() }
        }
    }

    private suspend fun deleteRows() {
        dao.deleteQueue()
        dao.deleteConflictVersions()
        dao.deleteItems()
        dao.deleteOwner()
    }

    // --- Sending ---

    internal class Batch(val lastNumber: Long, val revisions: List<PushedRevision>)

    /** The next Revisions after the queue number [after], for one request. From now on they do not change any more. */
    internal suspend fun startSending(session: String, after: Long): Batch? = ownedTransaction(session) {
        var bytes = 0
        val queue = dao.queueAfter(after, MAXIMUM_REVISIONS_PER_PUSH)
        val batch = queue.filterIndexed { index, revision ->
            bytes += revision.content.toByteArray().size + revision.resolves.length
            index == 0 || bytes <= MAXIMUM_PUSH_CONTENT_BYTES
        }
        val revisions = batch.mapNotNull { revision ->
            if (!revision.isSending) dao.putQueued(revision.copy(isSending = true))
            dao.item(revision.itemId)?.let { revision.toPushedRevision(it) }
        }
        Batch(batch.lastOrNull()?.number ?: after, revisions)
    }

    /**
     * Takes over what the Core said to each Revision. A rejected Revision stays in the queue with everything that came
     * after it at the same Item. Returns why Revisions were rejected.
     */
    internal suspend fun finishSending(session: String, results: List<PushResult>): Set<Rejection?>? = ownedTransaction(session) {
        val rejections = mutableSetOf<Rejection?>()
        for (result in results) {
            val revision = dao.queued(result.revisionId.toString()) ?: continue
            val item = dao.item(revision.itemId) ?: continue
            // After a reload the device also sends Revisions that the Core made itself. It still has this one.
            val isKnown = result.rejection == Rejection.ID_TAKEN && revision.id == item.revisionId
            if (result.outcome != PushOutcome.REJECTED || isKnown) {
                dao.removeQueued(revision.id)
                dao.putItem(item.copy(revisionId = revision.id))
            } else {
                rejections += result.rejection
                // The Core did not store the Revision, so it may change again.
                val parentId = if (result.rejection == Rejection.UNKNOWN_PARENT) null else revision.parentId
                val decidedVersionIds = dao.queueOf(item.id).flatMap { it.resolvedIds() }.toSet()
                dao.removeQueueOf(item.id)
                dao.enqueue(item.asRevision(revision.id, parentId, decidedVersionIds).copy(number = revision.number))
            }
        }
        rejections
    }

    /**
     * The Core has an older state than the device, for example after a restore: fetch everything again and send what the
     * Core lacks. The Core ignores a Revision that it has, so the device sends the one of every Item. It counts as sent:
     * a later change must not take its ID.
     */
    internal suspend fun reload(session: String, dataState: String): Unit? = ownedTransaction(session) { owner ->
        queueAllOf(owner, dataState)
    }

    private suspend fun queueAllOf(owner: LocalOwner, dataState: String?) {
        for (item in dao.itemsWithoutQueue()) {
            if (item.revisionId != null) dao.enqueue(item.asRevision(item.revisionId, parentId = null).copy(isSending = true))
        }
        dao.putOwner(owner.copy(lastChange = 0, dataState = dataState))
    }

    // --- Fetching ---

    /** Says how far the device has fetched the Items. */
    internal suspend fun owner(session: String): LocalOwner? = ownedTransaction(session) { it }

    /**
     * Stores a page of changes. An Item with a change of this device keeps its state: the Core merges that change when it
     * arrives and then names the Item again.
     */
    internal suspend fun store(session: String, page: Changes): Unit? = ownedTransaction(session) { owner ->
        for (changed in page.items) {
            val id = changed.id.toString()
            if (dao.queueOf(id).isNotEmpty()) continue
            val revision = changed.revision
            dao.putItem(
                LocalItem(
                    id = id,
                    module = changed.module,
                    itemType = changed.itemType,
                    revisionId = revision.id.toString(),
                    encoding = revision.encoding,
                    content = revision.content,
                    deleted = revision.deleted,
                    editedAt = revision.createdAt.toInstant().toEpochMilli(),
                ),
            )
            dao.removeConflictVersionsOf(id)
            dao.addConflictVersions(changed.conflicts.flatMap { it.toLocalVersions(id) })
        }
        dao.putOwner(owner.copy(lastChange = page.lastChange, dataState = page.dataState.toString()))
    }

    private suspend fun <T> transaction(block: suspend () -> T): T =
        database.useWriterConnection { connection -> connection.immediateTransaction { block() } }

    private suspend fun <T> ownedTransaction(session: String, block: suspend (LocalOwner) -> T): T? = transaction {
        dao.owner()?.takeIf { it.sessionFingerprint == session }?.let { block(it) }
    }

    private companion object {
        const val MAXIMUM_REVISIONS_PER_PUSH = 100

        /** In `QueuedRevision.resolves`. */
        const val ID_SEPARATOR = " "

        /** The Core takes 1 MB. The JSON around a content can double its size, and a slow network must send it in time. */
        const val MAXIMUM_PUSH_CONTENT_BYTES = MAXIMUM_CONTENT_BYTES

        fun LocalItem.asRevision(id: String, parentId: String?, decidedVersionIds: Set<String> = emptySet()) = QueuedRevision(
            id = id,
            itemId = this.id,
            parentId = parentId,
            encoding = encoding,
            content = content,
            deleted = deleted,
            resolves = joinIds(decidedVersionIds),
        )

        fun joinIds(ids: Set<String>) = ids.joinToString(ID_SEPARATOR)

        fun QueuedRevision.resolvedIds() = resolves.split(ID_SEPARATOR).filterTo(mutableSetOf()) { it.isNotEmpty() }

        fun Conflict.toLocalVersions(itemId: String) = versions.map {
            LocalConflictVersion(
                id = it.id.toString(),
                itemId = itemId,
                entryId = entryId,
                field = field,
                encoding = it.encoding,
                content = it.content,
            )
        }

        fun QueuedRevision.toPushedRevision(item: LocalItem) = PushedRevision(
            id = UUID.fromString(id),
            itemId = UUID.fromString(itemId),
            module = item.module,
            itemType = item.itemType,
            parentId = parentId?.let(UUID::fromString),
            encoding = encoding,
            content = content,
            deleted = deleted,
            // Never `null`, which the Core refuses.
            resolves = resolvedIds().mapTo(mutableSetOf(), UUID::fromString),
        )
    }
}

/** Of one Item, the same limit as in the Core. */
internal const val MAXIMUM_CONTENT_BYTES = 256 * 1024
