package com.akfaiz.cabpilot.core

import java.io.File
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.data.PmtilesArchive

/** Reads the archive the Rust writer wrote (docs/protocol/fixtures/package.pmtiles, kept current by a Rust test). */
class PmtilesArchiveTest {
    private val fixture = File(requireNotNull(System.getProperty("cabpilot.fixtures")), "package.pmtiles")

    @Test
    fun the_metadata_and_pictures_of_the_archive_the_rust_writer_wrote_are_read() {
        val archive = PmtilesArchive.open(fixture)
        assertEquals("1", archive.text("schema_version"))
        assertEquals("pbf", archive.text("format"))
        assertEquals("416C6578", archive.text("profile_id"))
        assertEquals("Alex", archive.text("profile_name"))
        assertEquals("6", archive.text("minzoom"))
        assertNull(archive.text("nothing"))
        assertEquals(listOf("facility-gas", "itcc"), archive.imageNames().sorted())
        assertContentEquals(byteArrayOf(9, 8, 7, 6), archive.image("facility-gas", 100))
        assertContentEquals(byteArrayOf(-119, 80, 78, 71, 1, 2, 3), archive.image("itcc", 100))
        assertNull(archive.image("itcc", 3), "longer than the limit")
        assertNull(archive.image("missing", 100))
    }

    @Test
    fun the_heights_are_copied_to_a_file_of_their_own_once() {
        val dir = kotlin.io.path.createTempDirectory("pmtiles-test").toFile()
        try {
            val file = File(fixture.parentFile, "package-heights.pmtiles").copyTo(File(dir, "map.pmtiles"))
            val target = File(dir, "map.heights.pmtiles")
            val archive = PmtilesArchive.open(file)
            assertTrue(archive.copyHeights(target))
            assertContentEquals(ByteArray(200) { it.toByte() }, target.readBytes())
            assertEquals(setOf("map.pmtiles", "map.heights.pmtiles"), dir.list().orEmpty().toSet(), "no unfinished copy is left")
            // A whole copy is kept as it is, one of another length is made again.
            target.writeBytes(ByteArray(200))
            assertTrue(archive.copyHeights(target))
            assertContentEquals(ByteArray(200), target.readBytes())
            target.writeBytes(ByteArray(7))
            assertTrue(archive.copyHeights(target))
            assertEquals(200, target.length())
            // A package cut short has none.
            target.delete()
            file.writeBytes(file.readBytes().dropLast(1).toByteArray())
            assertFalse(PmtilesArchive.open(file).copyHeights(target))
            assertFalse(target.exists())
            assertFalse(PmtilesArchive.open(fixture).copyHeights(target), "a package without heights")
        } finally {
            dir.deleteRecursively()
        }
    }

    @Test
    fun a_file_that_is_not_a_pmtiles_v3_archive_is_refused() {
        val good = fixture.readBytes()
        val dir = kotlin.io.path.createTempDirectory("pmtiles-test").toFile()
        try {
            fun refused(name: String, bytes: ByteArray) {
                val file = File(dir, name).apply { writeBytes(bytes) }
                assertFailsWith<IllegalStateException>(name) { PmtilesArchive.open(file) }
            }
            refused("short", good.copyOf(50))
            refused("magic", good.copyOf().also { it[0] = 'X'.code.toByte() })
            refused("version", good.copyOf().also { it[7] = 2 })
            refused("compression", good.copyOf().also { it[98] = 1 })
            // A metadata section that runs past the end of the file.
            refused("beyond", good.copyOf().also { it[32] = -1; it[33] = 0x7f })
        } finally {
            dir.deleteRecursively()
        }
    }
}
