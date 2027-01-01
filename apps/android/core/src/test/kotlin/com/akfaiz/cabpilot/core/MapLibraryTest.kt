package com.akfaiz.cabpilot.core

import java.io.File
import java.nio.file.Files
import kotlin.test.AfterTest
import kotlin.test.BeforeTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.data.MapFiles
import com.akfaiz.cabpilot.core.data.MapLibrary
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.VectorManifest

class MapLibraryTest {
    private lateinit var dir: File
    private var now = 1_000_000_000L
    private lateinit var library: MapLibrary

    @BeforeTest
    fun setUp() {
        dir = Files.createTempDirectory("cabpilot-library-test").toFile()
        library = MapLibrary(dir, maxMaps = 3, partialMaxAgeMs = 1000, clock = { now })
    }

    @AfterTest
    fun tearDown() {
        dir.deleteRecursively()
    }

    /** A package of [seed] bytes as the app would hold it after a verified download. */
    private fun download(seed: Int, module: String = "europe", source: String = "source-$seed"): VectorManifest {
        val bytes = ByteArray(50 + seed) { (it + seed).toByte() }
        val manifest = manifestFor(bytes).copy(mapId = "blake3:$seed", module = module, sourceMapId = source)
        MapFiles(dir, manifest).packageFile.writeBytes(bytes)
        return manifest
    }

    private fun save(manifest: VectorManifest, tick: Long = 10): LocalMap {
        now += tick
        return library.save(manifest, MapFiles(dir, manifest).packageFile)
    }

    private fun hasPackage(manifest: VectorManifest) = MapFiles(dir, manifest).packageFile.exists()

    private fun shas() = library.list().map { it.manifest.sha256 }

    @Test
    fun eachProfileKeepsItsOwnMapOfTheSameMods() {
        val alex = ProfileRef("416C6578", "Alex")
        val finn = ProfileRef("46696E6E", "Finn")
        // Save each right after its download: housekeeping removes a package that has no manifest.
        val a = download(1, source = "same").copy(profile = alex).also { save(it) }
        val b = download(2, source = "same").copy(profile = finn).also { save(it) }
        assertEquals(setOf(a.sha256, b.sha256), shas().toSet(), "two profiles, two maps")
        // A newer build for the same profile replaces only that profile's map.
        val a2 = download(3, source = "same").copy(profile = alex).also { save(it) }
        assertEquals(setOf(a2.sha256, b.sha256), shas().toSet())
        assertEquals(alex, library.list().first { it.manifest.sha256 == a2.sha256 }.manifest.profile)
    }

    @Test
    fun aSavedMapIsListedWithItsManifestAndCanBeDeleted() {
        val a = download(1)
        val saved = save(a)
        assertEquals(a, saved.manifest)
        assertEquals(listOf(a), library.list().map { it.manifest })
        assertEquals(MapFiles(dir, a).packageFile, library.list().single().file)
        assertTrue(library.delete(a.sha256))
        assertTrue(library.list().isEmpty())
        assertFalse(hasPackage(a))
        assertFalse(library.delete(a.sha256), "nothing left to delete")
        assertFalse(library.delete("../../etc/passwd"), "only digests name a map")
    }

    @Test
    fun aNewerBuildOfTheSameSourceReplacesTheOlderOnly() {
        // Each is saved as soon as it is downloaded, as the app does.
        val old = download(1, source = "mods-a").also { save(it) }
        val other = download(2, source = "mods-b").also { save(it) }
        val otherModule = download(3, module = "usa", source = "mods-a").also { save(it) }
        assertEquals(3, library.list().size)
        val newer = download(4, source = "mods-a").also { save(it) }
        assertEquals(setOf(newer.sha256, other.sha256, otherModule.sha256), shas().toSet())
        assertFalse(hasPackage(old), "the replaced package is gone from disk")
    }

    @Test
    fun anUpdateTakesThePlaceOfTheMapItIsOfAndOfNoOtherEvenInAFullLibrary() {
        val (old, second, third) = (1..3).map { download(it).also { m -> save(m) } }
        now += 10
        library.markOpened(old.sha256)
        val update = download(4)
        now += 10
        library.save(update, MapFiles(dir, update).packageFile, replaces = old.sha256)
        assertEquals(setOf(update.sha256, second.sha256, third.sha256), shas().toSet())
        assertFalse(hasPackage(old))
    }

    @Test
    fun theLeastRecentlyOpenedMapsGoFirstWhenOverTheCap() {
        val maps = (1..3).map { download(it).also { m -> save(m) } }
        assertEquals(maps.map { it.sha256 }.reversed(), shas(), "most recently saved first")
        now += 10
        library.markOpened(maps[0].sha256)
        assertEquals(maps[0].sha256, shas().first())
        val fourth = download(4).also { save(it) }
        // Over the cap of 3: the least recently opened (maps[1]) is evicted, never the new one or the opened one.
        assertEquals(setOf(fourth.sha256, maps[0].sha256, maps[2].sha256), shas().toSet())
        assertFalse(hasPackage(maps[1]))
        assertTrue(shas().size <= 3)
    }

    @Test
    fun damagedOrIncompleteEntriesAreNotOfferedAndAreCleanedUp() {
        val good = download(1).also { save(it) }
        val wrongSize = download(2).also { save(it) }
        val badJson = download(4).also { save(it) }
        // A package with no manifest at all, such as one left by an interrupted save.
        val noManifest = download(3)
        // Truncate one package and break one manifest.
        MapFiles(dir, wrongSize).packageFile.writeBytes(ByteArray(3))
        File(dir, "${badJson.sha256}.manifest.json").writeText("{ not json")
        assertEquals(listOf(good.sha256), shas())
        val removed = library.cleanup()
        assertEquals(setOf(good.sha256), shas().toSet())
        assertFalse(hasPackage(wrongSize))
        assertFalse(hasPackage(badJson))
        assertFalse(hasPackage(noManifest), "a package without its manifest cannot be opened offline")
        assertTrue(removed >= 4, "removed $removed")
        assertFalse(File(dir, "${wrongSize.sha256}.manifest.json").exists())
    }

    @Test
    fun aManifestMustBelongToItsFileName() {
        val a = download(1)
        val b = download(2)
        save(a)
        // b's manifest under a's name: the digests disagree.
        File(dir, "${a.sha256}.manifest.json").writeText(ProtocolJson.encodeToString(VectorManifest.serializer(), b))
        assertTrue(library.list().isEmpty())
    }

    @Test
    fun staleDownloadsAreDroppedButAFreshOneIsKeptForResuming() {
        val stale = File(dir, "${"a".repeat(64)}.pmtiles.partial").apply { writeBytes(byteArrayOf(1)); setLastModified(now - 5000) }
        val fresh = File(dir, "${"b".repeat(64)}.pmtiles.partial").apply { writeBytes(byteArrayOf(1)); setLastModified(now - 500) }
        val leftoverTemp = File(dir, "${"c".repeat(64)}.manifest.json.tmp").apply { writeText("x") }
        val unrelated = File(dir, "notes.txt").apply { writeText("not ours") }
        val oddName = File(dir, "short.pmtiles").apply { writeText("not a digest name") }
        library.cleanup()
        assertFalse(stale.exists())
        assertTrue(fresh.exists())
        assertFalse(leftoverTemp.exists())
        assertTrue(unrelated.exists(), "files with other names are left alone")
        assertTrue(oddName.exists(), "only digest-named files are managed")
    }

    @Test
    fun deletingAMapAlsoDropsItsPartialDownload() {
        val a = download(1)
        save(a)
        val partial = MapFiles(dir, a).partialFile.apply { writeBytes(byteArrayOf(1, 2)) }
        library.delete(a.sha256)
        assertFalse(partial.exists())
    }

    @Test
    fun theHeightsOfAMapStayAndGoWithIt() {
        val a = download(1)
        save(a)
        fun heights(sha256: String, end: String = "") = File(dir, "$sha256.heights.pmtiles$end").apply { writeBytes(byteArrayOf(1)) }
        val own = heights(a.sha256)
        val orphan = heights("d".repeat(64))
        val unfinished = heights(a.sha256, ".tmp")
        library.cleanup()
        assertTrue(own.exists())
        assertFalse(orphan.exists())
        assertFalse(unfinished.exists())
        library.delete(a.sha256)
        assertFalse(own.exists())
    }
}
