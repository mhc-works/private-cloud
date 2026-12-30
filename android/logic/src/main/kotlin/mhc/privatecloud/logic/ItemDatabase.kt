package mhc.privatecloud.logic

import androidx.room.AutoMigration
import androidx.room.Dao
import androidx.room.Database
import androidx.room.Embedded
import androidx.room.Entity
import androidx.room.Index
import androidx.room.Insert
import androidx.room.PrimaryKey
import androidx.room.Query
import androidx.room.RoomDatabase
import androidx.room.Upsert
import kotlinx.coroutines.flow.Flow

/** An Item as this device shows it, with the changes that still wait for the Sync. */
@Entity(tableName = "items")
data class LocalItem(
    @PrimaryKey val id: String,
    val module: String,
    val itemType: String,
    /** The latest Revision of this Item that the Core has, as far as the device knows; `null` until it has one. */
    val revisionId: String?,
    val encoding: String,
    val content: String,
    val deleted: Boolean,
    /** Milliseconds since the epoch. */
    val editedAt: Long,
    /** The Core has open Conflicts. Their content stays there: Android cannot read rows of more than 2 MB. */
    val hasConflict: Boolean = false,
)

/** A Revision that the Core does not have yet, as far as the device knows. */
@Entity(tableName = "queued_revisions", indices = [Index("id", unique = true), Index("itemId")])
data class QueuedRevision(
    /** The order of sending. */
    @PrimaryKey(autoGenerate = true) val number: Long = 0,
    val id: String,
    val itemId: String,
    val parentId: String?,
    val encoding: String,
    val content: String,
    val deleted: Boolean,
    /**
     * It was sent at least once, so the Core may have it. It never changes again: the Core ignores another content with
     * the same ID. A further change becomes the next Revision.
     */
    val isSending: Boolean = false,
)

/** Whose Items these are, and how far the device has fetched them. There is at most one row. */
@Entity(tableName = "owner")
data class LocalOwner(
    val coreAddress: String,
    val userId: String,
    /** Fingerprint of the token with which the Core named this User. */
    val sessionFingerprint: String,
    /** The `since` of the next request. */
    val lastChange: Long = 0,
    /** The state of the data that `lastChange` counts in. A restore of the Core changes it. `null` until the Core named it. */
    val dataState: String? = null,
    @PrimaryKey val number: Int = 0,
)

data class ListedItem(@Embedded val item: LocalItem, val isWaiting: Boolean)

@Dao
interface ItemDao {
    @Query("SELECT * FROM owner")
    suspend fun owner(): LocalOwner?

    @Query("SELECT * FROM owner")
    fun ownerFlow(): Flow<LocalOwner?>

    @Upsert
    suspend fun putOwner(owner: LocalOwner)

    @Query("SELECT * FROM items WHERE id = :id")
    suspend fun item(id: String): LocalItem?

    @Upsert
    suspend fun putItem(item: LocalItem)

    @Query("SELECT * FROM items WHERE id NOT IN (SELECT itemId FROM queued_revisions)")
    suspend fun itemsWithoutQueue(): List<LocalItem>

    @Query(
        """SELECT *, EXISTS (SELECT 1 FROM queued_revisions WHERE itemId = items.id) AS isWaiting FROM items
           WHERE module = :module AND itemType = :itemType AND NOT deleted ORDER BY editedAt DESC""",
    )
    fun listedItems(module: String, itemType: String): Flow<List<ListedItem>>

    @Query("SELECT COUNT(DISTINCT itemId) FROM queued_revisions")
    fun waitingCount(): Flow<Int>

    @Query("SELECT EXISTS (SELECT 1 FROM queued_revisions)")
    suspend fun hasQueue(): Boolean

    @Query("SELECT * FROM queued_revisions WHERE number > :number ORDER BY number LIMIT :limit")
    suspend fun queueAfter(number: Long, limit: Int): List<QueuedRevision>

    @Query("SELECT * FROM queued_revisions WHERE itemId = :itemId ORDER BY number")
    suspend fun queueOf(itemId: String): List<QueuedRevision>

    @Query("SELECT * FROM queued_revisions WHERE id = :id")
    suspend fun queued(id: String): QueuedRevision?

    @Insert
    suspend fun enqueue(revision: QueuedRevision)

    @Upsert
    suspend fun putQueued(revision: QueuedRevision)

    @Query("DELETE FROM queued_revisions WHERE id = :id")
    suspend fun removeQueued(id: String)

    @Query("DELETE FROM queued_revisions WHERE itemId = :itemId")
    suspend fun removeQueueOf(itemId: String)

    @Query("DELETE FROM queued_revisions")
    suspend fun deleteQueue()

    @Query("DELETE FROM items")
    suspend fun deleteItems()

    @Query("DELETE FROM owner")
    suspend fun deleteOwner()
}

/** The local database of the App: the user interface reads only from here and never waits for the network. */
@Database(
    entities = [LocalItem::class, QueuedRevision::class, LocalOwner::class],
    version = 2,
    autoMigrations = [AutoMigration(from = 1, to = 2)],
)
abstract class ItemDatabase : RoomDatabase() {
    abstract fun items(): ItemDao
}
