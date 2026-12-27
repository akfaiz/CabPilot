package com.akfaiz.cabpilot.core.domain

import java.io.File
import java.io.IOException
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray

/**
 * `MAJOR.MINOR.PATCH`, or one before it such as `0.2.0-beta.1`. The desktop app has the same rules (`release.rs`); both
 * read `docs/protocol/fixtures/releases.json`.
 */
data class AppVersion(val major: Int, val minor: Int, val patch: Int, val stage: Stage, val number: Int) : Comparable<AppVersion> {
    /** In the order they come out; [word] is how the version says it. */
    enum class Stage(val word: String) { ALPHA("alpha"), BETA("beta"), CANDIDATE("rc"), RELEASE("") }

    val isRelease: Boolean get() = stage == Stage.RELEASE

    override fun compareTo(other: AppVersion): Int =
        compareValuesBy(this, other, AppVersion::major, AppVersion::minor, AppVersion::patch, AppVersion::stage, AppVersion::number)

    override fun toString(): String = "$major.$minor.$patch" + if (isRelease) "" else "-${stage.word}.$number"

    companion object {
        private val pattern = Regex("""([0-9]+)\.([0-9]+)\.([0-9]+)(?:-(alpha|beta|rc)\.([0-9]+))?""")

        fun parse(text: String): AppVersion? {
            val (major, minor, patch, word, number) = pattern.matchEntire(text)?.destructured ?: return null
            return AppVersion(
                major.toIntOrNull() ?: return null,
                minor.toIntOrNull() ?: return null,
                patch.toIntOrNull() ?: return null,
                Stage.entries.first { it.word == word },
                if (word.isEmpty()) 0 else number.toIntOrNull() ?: return null,
            )
        }
    }
}

/** A newer version of this app and the file of it for this device. [sha256] is lowercase hex. */
data class ReleaseOffer(val version: AppVersion, val file: String, val size: Long, val sha256: String)

/** The answer is not one of GitHub's releases, or a file in it cannot be checked. */
class UnreadableReleaseException : IOException("The answer about releases cannot be used")

/** What was downloaded is not the file the release told of. */
class DamagedDownloadException : IOException("The download failed its SHA-256 or size check")

/** The releases of this app on the Internet. */
interface AppReleases {
    /** The newest version that is newer than [installed] and has the file [file] names, or null. */
    suspend fun newest(installed: AppVersion, file: (AppVersion) -> String): ReleaseOffer?

    /** Fetches the file into [directory], where it stands only once its size and SHA-256 are right. One that is there already is taken. */
    suspend fun download(offer: ReleaseOffer, directory: File, progress: (Float) -> Unit): File
}

/** The most an update may be: about five times the largest file of a release. */
const val MAX_UPDATE_BYTES: Long = 256L * 1024 * 1024

@Serializable
private data class Release(val tag_name: String, val draft: Boolean, val prerelease: Boolean, val assets: List<Asset>)

@Serializable
private data class Asset(val name: String, val size: Long, val digest: String? = null)

private val digestOfSha256 = Regex("sha256:([0-9a-f]{64})")

/** What of [answer], one release or a list of them, is offered to an app of version [installed]. */
fun newestRelease(answer: String, installed: AppVersion, file: (AppVersion) -> String): ReleaseOffer? {
    val releases = try {
        val json = ProtocolJson.parseToJsonElement(answer)
        (json as? JsonArray ?: listOf(json)).map { ProtocolJson.decodeFromJsonElement(Release.serializer(), it) }
    } catch (_: IllegalArgumentException) {
        throw UnreadableReleaseException()
    }
    val (version, asset) = releases.mapNotNull { release ->
        val version = release.tag_name.takeIf { it.startsWith("v") }?.let { AppVersion.parse(it.drop(1)) } ?: return@mapNotNull null
        val beforeRelease = release.prerelease || !version.isRelease
        if (release.draft || version <= installed || (beforeRelease && installed.isRelease)) return@mapNotNull null
        release.assets.firstOrNull { it.name == file(version) }?.let { version to it }
    }.maxByOrNull { it.first } ?: return null
    val sha256 = asset.digest?.let { digestOfSha256.matchEntire(it) }?.groupValues?.get(1)
    if (sha256 == null || asset.size !in 1..MAX_UPDATE_BYTES) throw UnreadableReleaseException()
    return ReleaseOffer(version, asset.name, asset.size, sha256)
}
