package com.akfaiz.cabpilot.core.data

import com.akfaiz.cabpilot.core.domain.AppReleases
import com.akfaiz.cabpilot.core.domain.AppVersion
import com.akfaiz.cabpilot.core.domain.DamagedDownloadException
import com.akfaiz.cabpilot.core.domain.NotEnoughSpaceException
import com.akfaiz.cabpilot.core.domain.ReleaseOffer
import com.akfaiz.cabpilot.core.domain.UnreadableReleaseException
import com.akfaiz.cabpilot.core.domain.newestRelease
import java.io.File
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.runInterruptible
import kotlinx.coroutines.withContext
import okhttp3.ConnectionSpec
import okhttp3.HttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response

/**
 * The one place where this app goes to the Internet: HTTPS to GitHub, with the certificates Android trusts. The addresses
 * are made here and never taken from an answer; a redirect is followed only to a host of GitHub's.
 */
class GitHubReleases(
    base: OkHttpClient = OkHttpClient(),
    private val api: String = "https://api.github.com/repos/akfaiz/CabPilot/releases",
    private val downloads: String = "https://github.com/akfaiz/CabPilot/releases/download",
    private val allowed: (HttpUrl) -> Boolean = ::isGitHub,
) : AppReleases {
    private val http = base.newBuilder()
        .connectionSpecs(listOf(ConnectionSpec.MODERN_TLS))
        .followSslRedirects(false)
        .connectTimeout(20, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        // Before every request, those after a redirect included.
        .addNetworkInterceptor { chain ->
            if (!allowed(chain.request().url)) throw UnreadableReleaseException()
            chain.proceed(chain.request())
        }
        .build()

    override suspend fun newest(installed: AppVersion, file: (AppVersion) -> String): ReleaseOffer? {
        // A release follows the releases; a version before one also follows those like it.
        val url = if (installed.isRelease) "$api/latest" else "$api?per_page=10"
        val answer = get(url) { response ->
            val source = response.body.source()
            if (source.request(MAX_ANSWER_BYTES + 1)) throw UnreadableReleaseException()
            source.readUtf8()
        }
        return newestRelease(answer, installed, file)
    }

    override suspend fun download(offer: ReleaseOffer, directory: File, progress: (Float) -> Unit): File = withContext(Dispatchers.IO) {
        val target = File(directory, offer.file)
        val check = { coroutineContext.ensureActive() }
        // Whatever else is there is of an older version, or was cut off.
        directory.listFiles()?.filter { it != target }?.forEach { it.delete() }
        if (fileMatchesDigest(target, offer.size, offer.sha256, check)) return@withContext target
        if (!directory.isDirectory && !directory.mkdirs()) throw IOException("Cannot create the folder for updates")
        if (directory.usableSpace < offer.size) throw NotEnoughSpaceException("Not enough space for the update")
        val partial = File(directory, "${offer.file}.part")
        try {
            get("$downloads/v${offer.version}/${offer.file}") { response ->
                partial.outputStream().use { output ->
                    val input = response.body.byteStream()
                    val buffer = ByteArray(64 * 1024)
                    var written = 0L
                    while (true) {
                        check()
                        val n = input.read(buffer)
                        if (n < 0) break
                        written += n
                        if (written > offer.size) throw DamagedDownloadException()
                        output.write(buffer, 0, n)
                        progress(written.toFloat() / offer.size)
                    }
                }
            }
            if (!fileMatchesDigest(partial, offer.size, offer.sha256, check)) throw DamagedDownloadException()
            target.delete()
            if (!partial.renameTo(target)) throw IOException("Cannot keep the checked update")
            target
        } finally {
            partial.delete()
        }
    }

    /** Cancelling interrupts the thread, which ends a call that waits for bytes. */
    private suspend fun <T> get(url: String, read: (Response) -> T): T = runInterruptible(Dispatchers.IO) {
        val request = Request.Builder().url(url).header("User-Agent", "CabPilot").build()
        http.newCall(request).execute().use { response ->
            if (!response.isSuccessful) throw IOException("HTTP ${response.code}")
            read(response)
        }
    }

    companion object {
        private const val MAX_ANSWER_BYTES = 2L * 1024 * 1024

        fun isGitHub(url: HttpUrl): Boolean =
            url.isHttps && url.port == 443 && (url.host == "github.com" || url.host == "api.github.com" || url.host.endsWith(".githubusercontent.com"))
    }
}
