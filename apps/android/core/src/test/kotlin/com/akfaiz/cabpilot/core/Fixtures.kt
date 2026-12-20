package com.akfaiz.cabpilot.core

import java.io.File
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.Json

/** The files shared with the Rust tests (docs/protocol/fixtures). */
object Fixtures {
    private val directory = File(requireNotNull(System.getProperty("cabpilot.fixtures")) { "cabpilot.fixtures is not set" })

    fun json(name: String): JsonObject =
        Json.parseToJsonElement(File(directory, name).readText(Charsets.UTF_8)) as JsonObject
}

/** Same JSON value, comparing numbers by value so 22.5 and 22.50 are equal. */
fun semanticallyEqual(a: JsonElement, b: JsonElement): Boolean = when {
    a is JsonNull && b is JsonNull -> true
    a is JsonObject && b is JsonObject ->
        a.keys == b.keys && a.keys.all { semanticallyEqual(a.getValue(it), b.getValue(it)) }
    a is JsonArray && b is JsonArray -> a.size == b.size && a.indices.all { semanticallyEqual(a[it], b[it]) }
    a is JsonPrimitive && b is JsonPrimitive ->
        if (!a.isString && !b.isString) {
            val x = a.content.toDoubleOrNull()
            val y = b.content.toDoubleOrNull()
            if (x != null && y != null) x == y else a.content == b.content
        } else {
            a.isString == b.isString && a.content == b.content
        }
    else -> false
}
