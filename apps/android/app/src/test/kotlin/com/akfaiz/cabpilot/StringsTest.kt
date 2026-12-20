package com.akfaiz.cabpilot

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import com.akfaiz.cabpilot.ui.UiText

/**
 * The rules that keep the app ready for a second language: every word lives in `strings.xml`, each translation
 * has the same names and the same numbered arguments, and nothing in the code shows words of its own.
 */
class StringsTest {
    private val main = File("src/main")
    private val argument = Regex("%\\d+\\$[sd]")

    /** `name -> text` of one `strings.xml`. Gradle runs unit tests from the module folder. */
    private fun read(folder: String): Map<String, String> {
        val xml = File(main, "res/$folder/strings.xml").readText()
        return Regex("""<string name="([a-z0-9_]+)"[^>]*>(.*?)</string>""", RegexOption.DOT_MATCHES_ALL)
            .findAll(xml).associate { it.groupValues[1] to it.groupValues[2] }
    }

    private fun kotlinSources(): List<File> =
        File(main, "kotlin").walkTopDown().filter { it.isFile && it.extension == "kt" }.toList()

    @Test
    fun every_string_has_words_and_only_numbered_arguments() {
        val strings = read("values")
        assertTrue(strings.isNotEmpty())
        for ((name, text) in strings) {
            assertTrue("$name is empty", text.isNotBlank())
            assertTrue("$name has an unnumbered argument: $text", !Regex("%[sd]").containsMatchIn(text))
            assertTrue("$name starts or ends with a space, which Android would trim: '$text'", text == text.trim())
        }
    }

    @Test
    fun every_translation_has_the_same_names_and_arguments_as_the_english() {
        val english = read("values")
        val translations = File(main, "res").listFiles().orEmpty()
            .filter { it.isDirectory && it.name.startsWith("values-") && File(it, "strings.xml").exists() }
        for (folder in translations) {
            val translated = read(folder.name)
            assertEquals("${folder.name} must translate exactly the English names", english.keys, translated.keys)
            for ((name, original) in english) {
                assertEquals(
                    "${folder.name}/$name arguments",
                    argument.findAll(original).map { it.value }.sorted().toList(),
                    argument.findAll(translated.getValue(name)).map { it.value }.sorted().toList(),
                )
            }
        }
    }

    @Test
    fun every_translation_has_the_same_plurals_with_the_same_arguments() {
        fun plurals(folder: String): Map<String, List<String>> {
            val xml = File(main, "res/$folder/strings.xml").readText()
            return Regex("""<plurals name="([a-z0-9_]+)">(.*?)</plurals>""", RegexOption.DOT_MATCHES_ALL)
                .findAll(xml).associate { plural ->
                    // Each form must carry all the arguments the English has: the number of items differs by language.
                    plural.groupValues[1] to Regex("""<item[^>]*>(.*?)</item>""")
                        .findAll(plural.groupValues[2]).map { item -> argument.findAll(item.groupValues[1]).map { it.value }.sorted().joinToString() }
                        .toList()
                }
        }
        val english = plurals("values")
        val translations = File(main, "res").listFiles().orEmpty()
            .filter { it.isDirectory && it.name.startsWith("values-") && File(it, "strings.xml").exists() }
        for (folder in translations) {
            val translated = plurals(folder.name)
            assertEquals("${folder.name} must have exactly the English plurals", english.keys, translated.keys)
            for ((name, forms) in translated) {
                assertTrue("${folder.name}/$name has no form", forms.isNotEmpty())
                assertTrue("${folder.name}/$name forms must all have the arguments of the English: $forms", forms.all { it == english.getValue(name).first() })
            }
        }
    }

    @Test
    fun the_code_shows_no_words_of_its_own() {
        // Text("…"), a literal content description, or a literal passed as the words of a message.
        val literal = Regex("""Text\(\s*"|contentDescription\s*=\s*"|label\s*=\s*\{\s*Text\(\s*"|UiText\.Raw\(\s*"""")
        for (file in kotlinSources()) {
            file.readLines().forEachIndexed { index, line ->
                assertTrue("${file.name}:${index + 1} has words in code: ${line.trim()}", !literal.containsMatchIn(line))
            }
        }
    }

    @Test
    fun every_string_is_used_and_every_use_exists() {
        val names = read("values").keys
        val sources = kotlinSources().joinToString("\n") { it.readText() } + File(main, "AndroidManifest.xml").readText()
        val used = Regex("""R\.string\.([a-z0-9_]+)|@string/([a-z0-9_]+)""").findAll(sources)
            .map { it.groupValues[1].ifEmpty { it.groupValues[2] } }.toSet()
        assertEquals("used but missing", emptySet<String>(), used - names)
        assertEquals("defined but never used", emptySet<String>(), names - used)
    }
}
