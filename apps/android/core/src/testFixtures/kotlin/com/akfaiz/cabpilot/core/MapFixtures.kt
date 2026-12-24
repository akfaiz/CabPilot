package com.akfaiz.cabpilot.core

import java.io.File
import java.security.MessageDigest
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.RecordedRequest
import com.akfaiz.cabpilot.core.data.PmtilesArchive
import com.akfaiz.cabpilot.core.domain.AvailableMap
import com.akfaiz.cabpilot.core.domain.MAP_SCHEMA_VERSION
import com.akfaiz.cabpilot.core.domain.MercatorProjection
import com.akfaiz.cabpilot.core.domain.ProfileRef
import com.akfaiz.cabpilot.core.domain.VectorManifest
import com.akfaiz.cabpilot.core.domain.VectorTiles

/** Map packages and a fake PC for the characterization tests. All data is synthetic. */
object MapFixtures {
    /** The folder the Rust and Kotlin tests share. Gradle runs core tests with the property set, app tests from the module folder. */
    val fixtureDir: File = System.getProperty("cabpilot.fixtures")?.let(::File)
        ?: File("../../../docs/protocol/fixtures").canonicalFile

    val fixturePackage: File = File(fixtureDir, "package.pmtiles")

    fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it.toInt() and 255) }

    /** A manifest that describes [bytes], not necessarily a readable archive. */
    fun manifestFor(
        bytes: ByteArray,
        mapId: String = "blake3:test",
        sourceMapId: String = "blake3:source",
        profile: ProfileRef = ProfileRef("416C6578", "Alex"),
        game: String = "ets2",
    ): VectorManifest = VectorManifest(
        MAP_SCHEMA_VERSION, mapId, game, "europe", "base_game", null, "0.1.0", 2,
        MercatorProjection("cabpilot-mercator-v1", -1024.0, -1024.0, 2048.0),
        VectorTiles("mvt", "gzip", 4096, "xyz", 6, 14), listOf("roads"), 1, bytes.size.toLong(),
        sha256(bytes), listOf("roads"), emptyList(), sourceMapId, profile,
    )

    /** The manifest that matches docs/protocol/fixtures/package.pmtiles exactly: what [VectorPackage.verified] accepts. */
    fun fixtureManifest(): VectorManifest {
        val bytes = fixturePackage.readBytes()
        val archive = PmtilesArchive.open(fixturePackage)
        return manifestFor(
            bytes,
            mapId = requireNotNull(archive.text("map_id")),
            sourceMapId = requireNotNull(archive.text("source_map_id")),
            profile = ProfileRef(requireNotNull(archive.text("profile_id")), requireNotNull(archive.text("profile_name"))),
        )
    }

    fun available(manifest: VectorManifest, schemaVersion: Int = MAP_SCHEMA_VERSION) = AvailableMap(
        manifest.mapId, manifest.game, manifest.module, manifest.packageSize, manifest.sha256,
        manifest.sourceMapId, schemaVersion, manifest.profile,
    )
}

/** Serves one package the way the PC does: 200 for the whole file, 206 for `Range: bytes=N-`, with the ETag. */
class PackageDispatcher(private val bytes: ByteArray, private val etag: String) : Dispatcher() {
    val requests = java.util.concurrent.CopyOnWriteArrayList<RecordedRequest>()
    var corruptFrom: Int? = null
    var ignoreRange = false
    var wrongEtag = false
    var truncateTo: Int? = null
    var wrongContentRange = false

    override fun dispatch(request: RecordedRequest): MockResponse {
        requests += request
        val range = request.headers["Range"]?.removePrefix("bytes=")?.removeSuffix("-")?.toIntOrNull()
        val start = if (ignoreRange) 0 else range ?: 0
        var body = bytes.copyOfRange(start, bytes.size)
        corruptFrom?.let { c -> if (c >= start) body[c - start] = (body[c - start] + 1).toByte() }
        truncateTo?.let { body = body.copyOf(it) }
        val builder = MockResponse.Builder().body(okio.Buffer().write(body))
            .addHeader("ETag", if (wrongEtag) "\"bad\"" else etag)
        return if (start > 0) {
            builder.code(206).addHeader("Content-Range", if (wrongContentRange) "bytes 0-1/2" else "bytes $start-${bytes.size - 1}/${bytes.size}").build()
        } else {
            builder.code(200).build()
        }
    }
}

/** A PC that answers by path: [on] registers a handler for an exact encoded path; anything else is 404 with an api error. */
class RoutedDispatcher : Dispatcher() {
    private val handlers = HashMap<String, (RecordedRequest) -> MockResponse>()
    val requests = java.util.concurrent.CopyOnWriteArrayList<RecordedRequest>()

    fun on(path: String, handler: (RecordedRequest) -> MockResponse) {
        handlers[path] = handler
    }

    fun json(code: Int, body: String): MockResponse =
        MockResponse.Builder().code(code).addHeader("Content-Type", "application/json").body(body).build()

    override fun dispatch(request: RecordedRequest): MockResponse {
        requests += request
        val handler = handlers[request.url.encodedPath]
        return handler?.invoke(request) ?: json(404, """{"code":"not_found"}""")
    }
}
