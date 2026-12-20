package com.akfaiz.cabpilot

import android.content.Context
import com.akfaiz.cabpilot.core.MapFixtures
import com.akfaiz.cabpilot.core.domain.PairedServer
import com.akfaiz.cabpilot.core.data.VectorPackage
import com.akfaiz.cabpilot.core.data.PmtilesArchive
import com.akfaiz.cabpilot.core.domain.ProfileRef
import java.io.File
import java.nio.file.Files
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import com.akfaiz.cabpilot.ui.UiText
import com.akfaiz.cabpilot.ui.uiText

/** [UiText], [PairedServer] and [VectorPackage]. */
class UiTextAndPackageCharacterizationTest {
    private lateinit var dir: File

    @Before fun setUp() { dir = Files.createTempDirectory("cabpilot-vp").toFile() }
    @After fun tearDown() { dir.deleteRecursively() }

    // ---- UiText ----

    @Test
    fun uiText_wraps_a_resource_id_and_its_arguments_in_order() {
        assertEquals(UiText.Res(7, listOf("a", 2)), uiText(7, "a", 2))
        assertEquals(UiText.Res(7, emptyList()), uiText(7))
    }

    @Test
    fun a_raw_text_resolves_to_itself_without_touching_the_context() {
        val context: Context = FakeApplication()
        assertEquals("from the network", UiText.Raw("from the network").resolve(context))
    }

    // ---- PairedServer ----

    @Test
    fun a_paired_server_hides_its_token_in_toString_but_shows_where_it_is() {
        val server = PairedServer("sid", "My PC", "192.168.1.5", 7443, "pin-value", "dev", "token-value")
        val text = server.toString()
        assertEquals("PairedServer(serverId=sid, displayName=My PC, host=192.168.1.5, port=7443, token=<redacted>)", text)
        assertTrue(!text.contains("token-value"))
    }

    @Test
    fun a_paired_server_round_trips_through_json_and_ignores_fields_it_does_not_know() {
        val json = kotlinx.serialization.json.Json { ignoreUnknownKeys = true }
        val server = PairedServer("sid", "My PC", "h", 1, "p", "d", "t")
        val text = json.encodeToString(PairedServer.serializer(), server)
        assertEquals(server, json.decodeFromString(PairedServer.serializer(), text))
        assertEquals(server, json.decodeFromString(PairedServer.serializer(), text.dropLast(1) + ""","future":1}"""))
    }

    // ---- VectorPackage ----

    @Test
    fun a_package_whose_archive_matches_its_manifest_is_accepted_and_keeps_both() {
        val manifest = MapFixtures.fixtureManifest()
        val verified = VectorPackage.verified(manifest, MapFixtures.fixturePackage)
        assertSame(manifest, verified.manifest)
        assertEquals(MapFixtures.fixturePackage, verified.file)
    }

    private fun message(change: (com.akfaiz.cabpilot.core.domain.VectorManifest) -> com.akfaiz.cabpilot.core.domain.VectorManifest): String? =
        assertThrows(IllegalStateException::class.java) {
            VectorPackage.verified(change(MapFixtures.fixtureManifest()), MapFixtures.fixturePackage)
        }.message

    @Test
    fun a_manifest_for_another_map_id_is_refused() {
        assertEquals("The package is not the map its manifest describes", message { it.copy(mapId = "blake3:other") })
    }

    @Test
    fun a_manifest_with_other_map_inputs_is_refused() {
        assertEquals("The package's map inputs differ from its manifest", message { it.copy(sourceMapId = "blake3:changed") })
    }

    @Test
    fun a_manifest_with_another_profile_id_or_name_is_refused() {
        assertEquals("The package's profile differs from its manifest", message { it.copy(profile = ProfileRef("00", "Ahmad")) })
        assertEquals("The package's profile differs from its manifest", message { it.copy(profile = ProfileRef("41686D6164", "Someone")) })
    }

    @Test
    fun the_checks_run_in_the_order_map_id_then_inputs_then_profile() {
        val wrong = { m: com.akfaiz.cabpilot.core.domain.VectorManifest ->
            m.copy(mapId = "x", sourceMapId = "y", profile = ProfileRef("z", "z"))
        }
        assertEquals("The package is not the map its manifest describes", message(wrong))
    }

    @Test
    fun a_file_that_is_not_an_archive_fails_in_the_archive_reader_not_in_the_manifest_checks() {
        val junk = File(dir, "junk.pmtiles").apply { writeBytes(ByteArray(10)) }
        val error = assertThrows(IllegalStateException::class.java) { VectorPackage.verified(MapFixtures.fixtureManifest(), junk) }
        assertEquals("Not a PMTiles archive", error.message)
    }

    @Test
    fun the_fixture_archive_really_is_schema_3_pbf() {
        val archive = PmtilesArchive.open(MapFixtures.fixturePackage)
        assertNotNull(archive.text("map_id"))
        assertEquals("3", archive.text("schema_version"))
        assertEquals("pbf", archive.text("format"))
    }
}
