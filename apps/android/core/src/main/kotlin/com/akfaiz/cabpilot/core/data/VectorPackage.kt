package com.akfaiz.cabpilot.core.data

import java.io.File
import com.akfaiz.cabpilot.core.domain.MAP_SCHEMA_VERSION
import com.akfaiz.cabpilot.core.domain.VectorManifest

/**
 * A map package that has passed the client rules of map-package: the download already checked size and
 * SHA-256 (`LanClient.downloadVectorMap` publishes nothing else), and here the archive's own metadata is read
 * (PMTiles v3) and compared with the manifest. Only then is the path handed to the map renderer,
 * which parses the tiles in native code.
 */
class VectorPackage private constructor(val manifest: VectorManifest, val file: File) {
    companion object {
        /** [file] must be a file whose size and SHA-256 were checked against [manifest]. */
        fun verified(manifest: VectorManifest, file: File): VectorPackage {
            val archive = PmtilesArchive.open(file)
            fun meta(name: String): String? = archive.text(name)
            check(meta("schema_version") == "$MAP_SCHEMA_VERSION" && meta("format") == "pbf") { "Not a CabPilot vector map package" }
            check(meta("map_id") == manifest.mapId) { "The package is not the map its manifest describes" }
            check(meta("source_map_id") == manifest.sourceMapId) { "The package's map inputs differ from its manifest" }
            check(meta("profile_id") == manifest.profile.id && meta("profile_name") == manifest.profile.name) {
                "The package's profile differs from its manifest"
            }
            return VectorPackage(manifest, file)
        }
    }
}
