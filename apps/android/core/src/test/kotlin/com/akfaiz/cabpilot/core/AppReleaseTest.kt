package com.akfaiz.cabpilot.core

import com.akfaiz.cabpilot.core.data.GitHubReleases
import com.akfaiz.cabpilot.core.domain.AppVersion
import com.akfaiz.cabpilot.core.domain.DamagedDownloadException
import com.akfaiz.cabpilot.core.domain.ReleaseOffer
import com.akfaiz.cabpilot.core.domain.UnreadableReleaseException
import com.akfaiz.cabpilot.core.domain.newestRelease
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.security.MessageDigest
import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mockwebserver3.MockResponse
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.tls.HandshakeCertificates

/** Which release is offered, by the fixture the desktop app reads too, and the client that fetches it. */
class AppReleaseTest {
    private val fixture = Fixtures.json("releases.json")
    private val pc = PinnedTestServer()
    private val directory: File = Files.createTempDirectory("cabpilot-updates").toFile()
    private val content = "the new version".repeat(9000).toByteArray()
    private val installed = AppVersion.parse("0.1.0")!!

    @AfterTest
    fun tearDown() {
        pc.close()
        directory.deleteRecursively()
    }

    private fun client(allowed: Boolean = true): GitHubReleases {
        val trust = HandshakeCertificates.Builder().addTrustedCertificate(pc.held.certificate).build()
        val base = OkHttpClient.Builder().sslSocketFactory(trust.sslSocketFactory(), trust.trustManager).build()
        val address = "https://localhost:${pc.port}"
        return GitHubReleases(base, "$address/api", "$address/files") { allowed }
    }

    private fun offer(of: ByteArray = content) = ReleaseOffer(
        AppVersion.parse("0.2.0")!!, "cabpilot-0.2.0-android-universal.apk", of.size.toLong(),
        MessageDigest.getInstance("SHA-256").digest(of).joinToString("") { "%02x".format(it) },
    )

    private fun serve(bytes: ByteArray) = pc.server.enqueue(MockResponse.Builder().body(okio.Buffer().write(bytes)).build())

    @Test
    fun versions_are_read_and_ordered_as_the_fixture_says() {
        val texts = fixture.getValue("ascending").jsonArray.map { it.jsonPrimitive.content }
        val versions = texts.map { AppVersion.parse(it)!! }
        assertTrue(versions.zipWithNext().all { (older, newer) -> older < newer })
        assertEquals(texts, versions.map { it.toString() })
        for (text in fixture.getValue("notVersions").jsonArray) assertNull(AppVersion.parse(text.jsonPrimitive.content), text.toString())
    }

    @Test
    fun a_release_is_offered_as_the_fixture_says() {
        val file = fixture.getValue("file").jsonPrimitive.content
        for (case in fixture.getValue("cases").jsonArray.map { it.jsonObject }) {
            val from = AppVersion.parse(case.getValue("installed").jsonPrimitive.content)!!
            val found = try {
                newestRelease(case.getValue("answer").toString(), from) { file.replace("{version}", it.toString()) }?.version?.toString()
            } catch (_: UnreadableReleaseException) {
                "unreadable"
            }
            val expected = case.getValue("offer").takeIf { it != JsonNull }?.jsonPrimitive?.content
            assertEquals(expected, found, case.getValue("name").toString())
        }
    }

    @Test
    fun only_github_over_https_is_asked() {
        for (url in listOf("https://api.github.com/a", "https://github.com/a", "https://release-assets.githubusercontent.com/a")) {
            assertTrue(GitHubReleases.isGitHub(url.toHttpUrl()), url)
        }
        for (url in listOf("http://github.com/a", "https://github.com:444/a", "https://github.com.example.org/a", "https://evilgithubusercontent.com/a", "https://127.0.0.1/a")) {
            assertFalse(GitHubReleases.isGitHub(url.toHttpUrl()), url)
        }
        assertFailsWith<UnreadableReleaseException> { runBlocking { client(allowed = false).newest(installed) { "x" } } }
        assertEquals(0, pc.server.requestCount)
    }

    @Test
    fun a_release_follows_the_releases_and_a_beta_the_betas_too() = runBlocking {
        repeat(2) { pc.server.enqueue(MockResponse(body = "[]")) }
        assertNull(client().newest(installed) { "x" })
        assertNull(client().newest(AppVersion.parse("0.2.0-beta.1")!!) { "x" })
        assertEquals("/api/latest", pc.server.takeRequest().url.encodedPath)
        assertEquals("/api?per_page=10", pc.server.takeRequest().url.run { "$encodedPath?$encodedQuery" })
    }

    @Test
    fun a_refusal_is_an_error_and_not_the_newest_version() {
        pc.server.enqueue(MockResponse(code = 403, body = "{}"))
        assertFailsWith<IOException> { runBlocking { client().newest(installed) { "x" } } }
    }

    @Test
    fun a_checked_file_is_kept_and_taken_again_without_a_second_download() = runBlocking {
        File(directory, "cabpilot-0.1.5-android-universal.apk").writeText("old")
        serve(content)
        var last = 0f
        val file = client().download(offer(), directory) { last = it }
        assertEquals("/files/v0.2.0/cabpilot-0.2.0-android-universal.apk", pc.server.takeRequest().url.encodedPath)
        assertEquals(1f, last)
        assertTrue(file.readBytes().contentEquals(content))
        assertEquals(listOf(file), directory.listFiles()!!.toList())
        assertEquals(file, client().download(offer(), directory) {})
        assertEquals(1, pc.server.requestCount)
    }

    @Test
    fun a_file_that_is_not_the_one_told_of_is_not_kept() {
        val other = content.clone().also { it[0] = 'T'.code.toByte() }
        for (served in listOf(other, content.copyOf(content.size - 1), content + 1)) {
            serve(served)
            assertFailsWith<DamagedDownloadException> { runBlocking { client().download(offer(), directory) {} } }
            assertEquals(0, directory.listFiles()!!.size)
        }
    }
}
