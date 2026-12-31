package com.akfaiz.cabpilot.core

import java.io.File
import kotlin.test.Test
import kotlin.test.assertEquals

/**
 * The packages of `:core` depend inward only:
 * `domain` imports neither `data` nor `presentation`; `data` and `presentation` import `domain` and not each other;
 * and nothing in `:core` imports Android. Reads the sources, so a wrong import fails here and not in review.
 */
class LayeringTest {
    private val sources = File("src/main/kotlin/com/akfaiz/cabpilot/core")

    private fun importsOf(layer: String): Map<String, List<String>> =
        File(sources, layer).walkTopDown().filter { it.isFile && it.extension == "kt" }.associate { file ->
            file.relativeTo(sources).path to file.readLines().filter { it.startsWith("import ") }.map { it.removePrefix("import ") }
        }

    private fun violations(layer: String, forbidden: List<String>): List<String> =
        importsOf(layer).flatMap { (file, imports) ->
            imports.filter { import -> forbidden.any { import.startsWith("com.akfaiz.cabpilot.core.$it.") } }.map { "$file imports $it" }
        }

    @Test
    fun the_sources_are_where_the_test_looks() {
        assertEquals(true, sources.isDirectory, "run from the :core module directory: ${File(".").absolutePath}")
        assertEquals(true, importsOf("domain").isNotEmpty())
    }

    @Test
    fun domain_does_not_depend_on_data_or_presentation() {
        assertEquals(emptyList(), violations("domain", listOf("data", "presentation")))
    }

    @Test
    fun data_does_not_depend_on_presentation() {
        assertEquals(emptyList(), violations("data", listOf("presentation")))
    }

    @Test
    fun presentation_does_not_depend_on_data() {
        assertEquals(emptyList(), violations("presentation", listOf("data")))
    }

    @Test
    fun core_does_not_import_android() {
        val android = sources.walkTopDown().filter { it.isFile && it.extension == "kt" }.flatMap { file ->
            file.readLines().filter { it.startsWith("import android.") || it.startsWith("import androidx.") }.map { "${file.name}: $it" }
        }.toList()
        assertEquals(emptyList(), android)
    }

    /**
     * Java's own methods that Android has only after version 8, the oldest the app runs on. They compile and pass
     * every test here, as those run on a PC, and crash the app on a phone; lint does not look into `:core`.
     */
    @Test
    fun core_does_not_call_java_methods_that_android_8_lacks() {
        val tooNew = Regex("""\.(readNBytes|readAllBytes|skipNBytes|transferTo|nullInputStream)\(|\b(List|Set|Map)\.(of|copyOf)\(|\bHexFormat\b|\bFiles\.(readString|writeString)\(""")
        val calls = sources.walkTopDown().filter { it.isFile && it.extension == "kt" }.flatMap { file ->
            file.readLines().filter { tooNew.containsMatchIn(it) }.map { "${file.name}: ${it.trim()}" }
        }.toList()
        assertEquals(emptyList(), calls)
    }
}
