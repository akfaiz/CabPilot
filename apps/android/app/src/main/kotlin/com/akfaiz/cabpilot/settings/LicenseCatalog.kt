package com.akfaiz.cabpilot.settings

import java.io.InputStream
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json

/** One piece of software, or a font, that is inside the app. [modules] are its libraries with their versions; [texts] the files of its license. */
@Serializable
data class LicensedComponent(
    val name: String,
    val license: String,
    val modules: List<String> = emptyList(),
    val texts: List<String>,
)

/** The licenses packed into the app by the `LicenseAssets` task of the build. [open] opens an asset by its path. */
class LicenseCatalog(private val open: (String) -> InputStream) {
    fun components(): List<LicensedComponent> = Json.decodeFromString(read("index.json"))

    /** The license in the blocks its empty lines make, so that a long one can be drawn a part at a time. */
    fun paragraphs(component: LicensedComponent): List<String> =
        component.texts.flatMap { file -> read(file).split(EMPTY_LINES).filter { it.isNotBlank() }.map(::unwrap) }

    /**
     * License files break their lines for a page of about 75 letters, which leaves ragged lines on a narrower screen.
     * A line that was full is joined with the next; a short one, a ruler, or one before a new item was meant to end.
     */
    private fun unwrap(block: String): String = buildString {
        var length = 0
        for (line in block.trimEnd().lines()) {
            val words = line.trim()
            val ruler = words.none(Char::isLetter)
            val wrapped = !ruler && length + 1 + words.substringBefore(' ').length >= FULL_LINE && !ITEM.containsMatchIn(words)
            if (isNotEmpty()) append(if (wrapped) ' ' else '\n')
            append(words)
            length = if (ruler) 0 else line.trimEnd().length
        }
    }

    private fun read(file: String): String =
        open("licenses/$file").bufferedReader().use { it.readText() }.replace("\r\n", "\n")

    private companion object {
        const val FULL_LINE = 60
        val ITEM = Regex("^([*•-] |\\(?[0-9a-z]{1,2}[.)] |Copyright |https?:)")
        val EMPTY_LINES = Regex("\n(?:[ \t]*\n)+")
    }
}
