package com.akfaiz.cabpilot

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Screens show what the view models give them. They never hold a credential or
 * talk to the PC: no `PairedServer` (key pin, token), no store, no session, no client, no connection manager.
 */
class UiLayerTest {
    private val ui = File("src/main/kotlin/com/akfaiz/cabpilot/ui")

    private val forbidden = listOf(
        "PairedServer", "PairedSession", "CredentialRepository", "CredentialStore",
        "LanClient", "LanApi", "LanApiFactory", "ConnectionManager", "MapLibrary", "ServerEndpoint",
        "GitHubReleases", "AppReleases",
    )

    @Test
    fun screens_import_no_credential_and_no_network_type() {
        val files = ui.walkTopDown().filter { it.isFile && it.extension == "kt" }.toList()
        assertTrue("run from the :app module directory: ${File(".").absolutePath}", files.isNotEmpty())
        val found = files.flatMap { file ->
            file.readLines()
                .filter { it.startsWith("import ") && forbidden.any { name -> it.endsWith(".$name") } }
                .map { "${file.relativeTo(ui).path}: $it" }
        }
        assertEquals(emptyList<String>(), found)
    }
}
