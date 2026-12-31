package mhc.privatecloud.logic

import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import androidx.sqlite.execSQL
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.io.File
import kotlin.io.path.createTempDirectory
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

/** An update of the App keeps the changes that the Core does not have yet. */
class ItemDatabaseTest {
    private val directory = createTempDirectory().toFile()

    @AfterTest
    fun deleteFiles() = check(directory.deleteRecursively())

    /** Creates the tables as version 1 of the database had them. */
    private fun createFirstVersion(databaseFile: File) {
        val schema = Json.parseToJsonElement(File("schemas/mhc.privatecloud.logic.ItemDatabase/1.json").readText())
        val database = schema.jsonObject.getValue("database").jsonObject
        val connection = BundledSQLiteDriver().open(databaseFile.path)
        for (entity in database.getValue("entities").jsonArray.map { it.jsonObject }) {
            val statements = listOf(entity) + entity["indices"]?.jsonArray.orEmpty().map { it.jsonObject }
            for (statement in statements) {
                val sql = statement.getValue("createSql").jsonPrimitive.content
                connection.execSQL(sql.replace("\${TABLE_NAME}", entity.getValue("tableName").jsonPrimitive.content))
            }
        }
        for (statement in database.getValue("setupQueries").jsonArray) connection.execSQL(statement.jsonPrimitive.content)
        connection.execSQL("INSERT INTO owner (coreAddress, userId, sessionFingerprint, lastChange, number) VALUES ('a', 'u', 's', 7, 0)")
        connection.execSQL(
            "INSERT INTO queued_revisions (id, itemId, encoding, content, deleted, isSending) VALUES ('r', 'i', 'json', '{}', 0, 0)",
        )
        connection.execSQL(
            """INSERT INTO items (id, module, itemType, revisionId, encoding, content, deleted, editedAt, hasConflict)
               VALUES ('i', 'checklists', 'checklist', 'p', 'json', '{}', 0, 5, 1)""",
        )
        connection.execSQL("PRAGMA user_version = 1")
        connection.close()
    }

    @Test
    fun `an update from version 1 keeps the owner, the Items and the queue`() = runBlocking {
        val databaseFile = File(directory, "items.db")
        createFirstVersion(databaseFile)

        val database = fileDatabase(databaseFile)
        val owner = checkNotNull(database.items().owner())
        assertEquals(0, owner.lastChange, "the next Sync fetches the versions of the open Conflicts")
        assertNull(owner.dataState)
        assertNull(owner.userName)
        val queued = database.items().queueOf("i").single()
        assertEquals("r" to "", queued.id to queued.resolves)
        assertEquals(
            LocalItem("i", "checklists", "checklist", "p", "json", "{}", deleted = false, editedAt = 5),
            database.items().item("i"),
        )
        database.close()
    }
}
