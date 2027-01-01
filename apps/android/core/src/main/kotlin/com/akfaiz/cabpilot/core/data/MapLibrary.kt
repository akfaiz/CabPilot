package com.akfaiz.cabpilot.core.data

import java.io.File
import java.io.IOException
import com.akfaiz.cabpilot.core.domain.LocalMap
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.VectorManifest

/**
 * The maps kept on this device, so that one can be opened without the PC.
 *
 * Next to every digest-named package ([MapFiles]) the verified manifest is kept as
 * `<sha256>.manifest.json`; a package without a readable manifest of its own digest and size cannot be
 * opened offline and is cleaned up. The library holds one package per game, module, source identity and
 * profile (a newer build replaces the older), at most [maxMaps] in all (the least recently opened go first), and
 * drops partial downloads that nobody resumed for [partialMaxAgeMs].
 *
 * A listed package has the manifest's size, not a verified digest: hash it with [MapFiles.matches]
 * before handing it to the archive reader or the renderer, as a fresh download is.
 */
class MapLibrary(
    private val dir: File,
    private val maxMaps: Int = 4,
    private val partialMaxAgeMs: Long = 7L * 24 * 60 * 60 * 1000,
    private val clock: () -> Long = System::currentTimeMillis,
) {
    init {
        require(maxMaps >= 1)
    }

    private fun manifestFile(sha256: String) = File(dir, "$sha256$MANIFEST_SUFFIX")
    private fun packageFile(sha256: String) = File(dir, "$sha256$PACKAGE_SUFFIX")
    private fun partialFile(sha256: String) = File(dir, "$sha256$PACKAGE_SUFFIX$PARTIAL_SUFFIX")
    private fun heightsFile(sha256: String) = File(dir, "$sha256$HEIGHTS_SUFFIX")

    /**
     * Keep [manifest]'s package, now in [packageFile] (verified by the caller), and remove what it replaces.
     * That is an older build of the same source, and the map [replaces] names by its digest: one it is the update of.
     * The manifest is written through a rename, so a half-written one is never read.
     */
    fun save(manifest: VectorManifest, packageFile: File, replaces: String? = null): LocalMap {
        require(packageFile == packageFile(manifest.sha256)) { "package is not in the library folder" }
        val target = manifestFile(manifest.sha256)
        val temporary = File(dir, "${manifest.sha256}$MANIFEST_SUFFIX.tmp")
        temporary.writeText(ProtocolJson.encodeToString(VectorManifest.serializer(), manifest))
        if (!temporary.renameTo(target)) {
            temporary.delete()
            throw IOException("Cannot save the map's manifest")
        }
        target.setLastModified(clock())
        list().filter { it.manifest.sha256 != manifest.sha256 && (it.manifest.sha256 == replaces || sameSource(it.manifest, manifest)) }
            .forEach { delete(it.manifest.sha256) }
        cleanup()
        return LocalMap(manifest, packageFile, target.lastModified())
    }

    /** The maps that can be opened, most recently opened first. Damaged or incomplete entries are skipped. */
    fun list(): List<LocalMap> = dir.listFiles().orEmpty()
        .mapNotNull { it.name.removeSuffix(MANIFEST_SUFFIX).takeIf { sha -> sha != it.name && isDigest(sha) } }
        .mapNotNull { sha -> read(sha) }
        .sortedByDescending { it.lastOpenedMs }

    private fun read(sha256: String): LocalMap? {
        val manifest = try {
            ProtocolJson.decodeFromString(VectorManifest.serializer(), manifestFile(sha256).readText())
        } catch (_: Exception) {
            return null
        }
        val file = packageFile(sha256)
        if (manifest.sha256 != sha256 || !file.isFile || file.length() != manifest.packageSize) return null
        return LocalMap(manifest, file, manifestFile(sha256).lastModified())
    }

    /** Note that the map was opened now, so it is the last to be evicted. */
    fun markOpened(sha256: String) {
        if (isDigest(sha256)) manifestFile(sha256).setLastModified(clock())
    }

    /** Remove a map, its manifest, the heights copied out of it and any partial download of it. */
    fun delete(sha256: String): Boolean {
        if (!isDigest(sha256)) return false
        val had = packageFile(sha256).exists() || manifestFile(sha256).exists()
        // The manifest first: without it the package is no longer offered.
        manifestFile(sha256).delete()
        packageFile(sha256).delete()
        partialFile(sha256).delete()
        heightsFile(sha256).delete()
        return had
    }

    /**
     * Remove files that cannot be used, stale partial downloads and the least recently opened maps beyond
     * [maxMaps]. Files with other names are left alone. Returns how many files were removed.
     */
    fun cleanup(): Int {
        var removed = 0
        val now = clock()
        val valid = list().map { it.manifest.sha256 }.toSet()
        for (file in dir.listFiles().orEmpty()) {
            val name = file.name
            val unusable = when {
                name.endsWith(MANIFEST_SUFFIX) -> isDigest(name.removeSuffix(MANIFEST_SUFFIX)) && name.removeSuffix(MANIFEST_SUFFIX) !in valid
                name.endsWith("$MANIFEST_SUFFIX.tmp") -> isDigest(name.removeSuffix("$MANIFEST_SUFFIX.tmp"))
                name.endsWith("$PACKAGE_SUFFIX$PARTIAL_SUFFIX") ->
                    isDigest(name.removeSuffix("$PACKAGE_SUFFIX$PARTIAL_SUFFIX")) && now - file.lastModified() > partialMaxAgeMs
                name.endsWith("$HEIGHTS_SUFFIX${PmtilesArchive.TEMPORARY_SUFFIX}") ->
                    isDigest(name.removeSuffix("$HEIGHTS_SUFFIX${PmtilesArchive.TEMPORARY_SUFFIX}"))
                name.endsWith(HEIGHTS_SUFFIX) -> isDigest(name.removeSuffix(HEIGHTS_SUFFIX)) && name.removeSuffix(HEIGHTS_SUFFIX) !in valid
                name.endsWith(PACKAGE_SUFFIX) -> isDigest(name.removeSuffix(PACKAGE_SUFFIX)) && name.removeSuffix(PACKAGE_SUFFIX) !in valid
                else -> false
            }
            if (unusable && file.delete()) removed++
        }
        for (old in list().drop(maxMaps)) {
            if (delete(old.manifest.sha256)) removed++
        }
        return removed
    }

    /** One package per game, module, source and profile: two profiles with the same mods each keep their own map. */
    private fun sameSource(a: VectorManifest, b: VectorManifest) =
        a.game == b.game && a.module == b.module && a.sourceMapId == b.sourceMapId && a.profile.id == b.profile.id

    private fun isDigest(text: String) = DIGEST.matches(text)

    private companion object {
        const val PACKAGE_SUFFIX = ".pmtiles"
        const val PARTIAL_SUFFIX = ".partial"
        const val HEIGHTS_SUFFIX = VectorPackage.HEIGHTS_SUFFIX
        const val MANIFEST_SUFFIX = ".manifest.json"
        val DIGEST = Regex("[0-9a-f]{64}")
    }
}
