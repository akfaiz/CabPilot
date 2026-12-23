package com.akfaiz.cabpilot

import com.akfaiz.cabpilot.settings.LicenseCatalog
import com.akfaiz.cabpilot.settings.LicensedComponent
import com.akfaiz.cabpilot.settings.LicensesViewModel
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

/** The licenses screens. That the list covers every library is the build's own check (`LicenseAssets`). */
@OptIn(ExperimentalCoroutinesApi::class)
class LicensesTest {
    private val files = mapOf(
        "licenses/index.json" to """[{"name":"A","license":"MIT","modules":["a:a 1.0"],"texts":["a.txt","b.txt"]},{"name":"B","license":"OFL-1.1","texts":["b.txt"]}]""",
        "licenses/a.txt" to "Title\r\n\r\n  first\r\n  second\r\n \r\n\r\nlast\r\n",
        "licenses/b.txt" to "other",
    )
    private var reads = 0
    private val catalog = LicenseCatalog { path -> reads++; files.getValue(path).byteInputStream() }

    @Before
    fun setUp() = Dispatchers.setMain(Dispatchers.Unconfined)

    @After
    fun tearDown() = Dispatchers.resetMain()

    @Test
    fun a_license_is_all_its_texts_in_blocks_that_keep_their_short_lines() {
        val (a, b) = catalog.components()
        assertEquals(listOf("Title", "first\nsecond", "last", "other"), catalog.paragraphs(a))
        assertEquals(emptyList<String>(), b.modules)
    }

    @Test
    fun lines_broken_for_the_width_of_a_page_are_joined_but_items_and_names_are_not() {
        val full = "Permission is hereby granted, free of charge, to any person who"
        val copyright = "Copyright (c) 2018-2021 A company with quite a long name, Inc. and others"
        val ruler = "-".repeat(70)
        val file = "$full\nobtains a copy.\n\n * $full\n   obtains it.\n * $full\n * last\n\n$copyright\n$copyright\n\n$ruler\nTITLE\n$ruler"
        val one = LicenseCatalog { file.byteInputStream() }
        assertEquals(
            listOf("$full obtains a copy.", "* $full obtains it.\n* $full\n* last", "$copyright\n$copyright", "$ruler\nTITLE\n$ruler"),
            one.paragraphs(LicensedComponent("A", "MIT", texts = listOf("a.txt"))),
        )
    }

    @Test
    fun joining_lines_loses_no_word_of_any_license() {
        val texts = File("../../../docs/licenses/texts").listFiles().orEmpty().toList() + File("../../../LICENSE")
        assertTrue(texts.size > 10)
        for (text in texts) {
            val whole = text.readText()
            val shown = LicenseCatalog { whole.byteInputStream() }.paragraphs(LicensedComponent("A", "MIT", texts = listOf("a.txt")))
            assertEquals(text.name, whole.split(Regex("\\s+")).filter { it.isNotEmpty() }, shown.joinToString(" ").split(Regex("\\s+")))
        }
    }

    @Test
    fun a_license_can_be_shown_before_the_list_was_opened_and_is_read_once() {
        val model = LicensesViewModel(catalog, Dispatchers.Unconfined)
        assertEquals("nothing is read before a screen asks", 0, reads)
        model.show("B")
        assertEquals("B", model.state.value.shown?.name)
        assertEquals(listOf("other"), model.state.value.paragraphs)
        model.load()
        model.show("B")
        assertEquals("the list and one text", 2, reads)
        model.show("gone")
        assertEquals("B", model.state.value.shown?.name)
    }

    @Test
    fun every_entry_names_texts_that_exist_and_are_told_apart_by_file_name() {
        val definition = File("licenses.json").readText()
        val texts = Regex(""""texts": \[([^\]]*)]""").findAll(definition).flatMap { it.groupValues[1].split(",") }.map { it.trim().trim('"') }.toSet()
        assertTrue(texts.isNotEmpty())
        for (text in texts) assertTrue("$text is missing", File("../../../$text").length() > 100)
        assertEquals("two texts would overwrite each other in the app", texts.size, texts.map { File(it).name.removeSuffix(".txt") }.toSet().size)
    }
}
