package com.akfaiz.cabpilot.core

import java.io.File
import kotlin.test.Test
import kotlin.test.assertContentEquals
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import com.akfaiz.cabpilot.core.data.PmtilesArchive

/** Reads the archive the Rust writer wrote (docs/protocol/fixtures/package.pmtiles, kept current by a Rust test). */
class PmtilesArchiveTest {
    private val fixture = File(requireNotNull(System.getProperty("cabpilot.fixtures")), "package.pmtiles")

    @Test
    fun the_metadata_and_pictures_of_the_archive_the_rust_writer_wrote_are_read() {
        val archive = PmtilesArchive.open(fixture)
        assertEquals("3", archive.text("schema_version"))
        assertEquals("pbf", archive.text("format"))
        assertEquals("41686D6164", archive.text("profile_id"))
        assertEquals("Ahmad", archive.text("profile_name"))
        assertEquals("6", archive.text("minzoom"))
        assertNull(archive.text("nothing"))
        assertEquals(listOf("facility-gas", "itcc"), archive.imageNames().sorted())
        assertContentEquals(byteArrayOf(9, 8, 7, 6), archive.image("facility-gas", 100))
        assertContentEquals(byteArrayOf(-119, 80, 78, 71, 1, 2, 3), archive.image("itcc", 100))
        assertNull(archive.image("itcc", 3), "longer than the limit")
        assertNull(archive.image("missing", 100))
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
