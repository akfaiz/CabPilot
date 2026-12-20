package com.akfaiz.cabpilot.core

import java.io.IOException
import java.nio.file.Files
import java.security.MessageDigest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import com.akfaiz.cabpilot.core.data.MapFiles
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.MercatorProjection
import com.akfaiz.cabpilot.core.domain.Navigation
import com.akfaiz.cabpilot.core.domain.Position
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.domain.VectorTiles
import com.akfaiz.cabpilot.core.domain.Vehicle

internal fun manifestFor(bytes: ByteArray): VectorManifest = VectorManifest(
    3, "blake3:test", "ets2", "europe", "base_game", null, "0.1.0", 2,
    MercatorProjection("cabpilot-mercator-v1", -1024.0, -1024.0, 2048.0),
    VectorTiles("mvt", "gzip", 4096, "xyz", 6, 14), listOf("roads", "prefabs"), 1, bytes.size.toLong(),
    MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it.toInt() and 255) },
    listOf("roads", "prefabs"), emptyList(), "blake3:source", ProfileRef("41686D6164", "Ahmad"),
)

class MapPackageTest {
    @Test
    fun markerRequiresFreshMatchingMapAndValidPose() {
        val manifest = manifestFor(byteArrayOf(1))
        val pose = Position(0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        val snapshot = TelemetrySnapshot(1, "test", 1, 0, GameStatus.DRIVING, GameKind.ETS2,
            Vehicle(), pose, Navigation(), sourceMapId = manifest.sourceMapId)
        assertEquals(pose, manifest.livePosition(snapshot, true))
        assertNull(manifest.livePosition(snapshot, false))
        // Only the identity of the mods and files counts: not the package's own id, not an unknown map.
        assertNull(manifest.livePosition(snapshot.copy(sourceMapId = null), true))
        assertNull(manifest.livePosition(snapshot.copy(sourceMapId = "changed-mods"), true))
        assertEquals(pose, manifest.copy(mapId = "other-zoom-package").livePosition(snapshot, true))
        // The extent is half-open: its far edge is already outside.
        assertNull(manifest.livePosition(snapshot.copy(position = pose.copy(x = 1024.0)), true))
        assertNull(manifest.livePosition(snapshot.copy(position = pose.copy(headingRad = Double.NaN)), true))
        assertNull(manifest.livePosition(snapshot.copy(game = GameKind.ATS), true))
    }

    @Test
    fun onlyVerifiedBytesArePublished() {
        val dir = Files.createTempDirectory("cabpilot-map-test").toFile()
        try {
            val bytes = ByteArray(100000) { (it % 251).toByte() }
            val files = MapFiles(dir, manifestFor(bytes))
            files.partialFile.writeBytes(bytes.copyOf(500))
            assertFalse(files.matches(files.partialFile))
            assertFalse(files.packageFile.exists())
            files.partialFile.writeBytes(bytes.clone().apply { this[9] = 99 })
            assertFailsWith<IOException> { files.finish() }
            assertFalse(files.partialFile.exists())
            assertFalse(files.packageFile.exists())
            files.partialFile.writeBytes(bytes)
            assertEquals(files.packageFile, files.finish())
            assertTrue(files.matches(files.packageFile))
            assertFalse(files.partialFile.exists())
        } finally {
            dir.deleteRecursively()
        }
    }
}
