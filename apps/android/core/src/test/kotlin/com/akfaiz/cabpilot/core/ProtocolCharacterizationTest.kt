package com.akfaiz.cabpilot.core

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import com.akfaiz.cabpilot.core.domain.ApiError
import com.akfaiz.cabpilot.core.domain.Credential
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.DestinationSourceSerializer
import com.akfaiz.cabpilot.core.domain.ErrorCode
import com.akfaiz.cabpilot.core.domain.GameKind
import com.akfaiz.cabpilot.core.domain.GameKindSerializer
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.GameStatusReport
import com.akfaiz.cabpilot.core.domain.GameStatusSerializer
import com.akfaiz.cabpilot.core.domain.JobPlaces
import com.akfaiz.cabpilot.core.domain.PairRequest
import com.akfaiz.cabpilot.core.domain.ProtocolException
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.RouteStatusSerializer
import com.akfaiz.cabpilot.core.domain.RouteStretch
import com.akfaiz.cabpilot.core.domain.RouteUpdate
import com.akfaiz.cabpilot.core.domain.SetDestination
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.domain.StretchKind
import com.akfaiz.cabpilot.core.domain.StretchKindSerializer
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.decodeStreamEvent

/** What Protocol.kt does today, beyond the shared fixtures. Test data is made up. */
class ProtocolCharacterizationTest {
    private val snapshotJson = """
        {"type":"telemetry.snapshot","schemaVersion":1,"sessionId":"s1","sequence":5,"timestampMs":1000,
         "gameStatus":"driving","game":"ets2","vehicle":{"speedMps":12.5},"navigation":{}}
    """.trimIndent()

    @Test
    fun an_unknown_enum_value_becomes_UNKNOWN_for_every_fallback_enum() {
        assertEquals(GameStatus.UNKNOWN, ProtocolJson.decodeFromString(GameStatusSerializer, "\"warp\""))
        assertEquals(GameKind.UNKNOWN, ProtocolJson.decodeFromString(GameKindSerializer, "\"euro\""))
        assertEquals(DestinationSource.UNKNOWN, ProtocolJson.decodeFromString(DestinationSourceSerializer, "\"x\""))
        assertEquals(RouteStatus.UNKNOWN, ProtocolJson.decodeFromString(RouteStatusSerializer, "\"x\""))
        assertEquals(StretchKind.UNKNOWN, ProtocolJson.decodeFromString(StretchKindSerializer, "\"x\""))
    }

    @Test
    fun enum_matching_is_case_sensitive() {
        assertEquals(GameStatus.UNKNOWN, ProtocolJson.decodeFromString(GameStatusSerializer, "\"DRIVING\""))
        assertEquals(GameStatus.DRIVING, ProtocolJson.decodeFromString(GameStatusSerializer, "\"driving\""))
    }

    @Test
    fun the_wire_names_of_the_enums_are_fixed() {
        assertEquals(
            listOf("disconnected", "stale", "paused", "driving", "unknown"),
            GameStatus.entries.map { it.wire },
        )
        assertEquals(listOf("ets2", "ats", "unknown"), GameKind.entries.map { it.wire })
        assertEquals(listOf("job", "user", "unknown"), DestinationSource.entries.map { it.wire })
        assertEquals(listOf("idle", "ready", "no_route", "no_route_data", "unknown"), RouteStatus.entries.map { it.wire })
        assertEquals(listOf("junction", "roundabout", "line", "u_turn", "unknown"), StretchKind.entries.map { it.wire })
    }

    @Test
    fun UNKNOWN_is_written_back_as_the_word_unknown_not_the_original_text() {
        val report = ProtocolJson.decodeFromString(GameStatusReport.serializer(), """{"status":"warp","game":"x","sessionId":"s"}""")
        assertEquals("""{"status":"unknown","game":"unknown","sessionId":"s"}""", ProtocolJson.encodeToString(GameStatusReport.serializer(), report))
    }

    @Test
    fun a_snapshot_encodes_absent_values_as_null_but_leaves_out_the_optional_extras() {
        val snapshot = ProtocolJson.decodeFromString(TelemetrySnapshot.serializer(), snapshotJson)
        val written = ProtocolJson.encodeToJsonElement(TelemetrySnapshot.serializer(), snapshot).jsonObject
        // explicitNulls: a Vehicle field that is absent is written as null.
        assertEquals(JsonPrimitive(null as String?), written.getValue("position"))
        assertEquals(JsonPrimitive(null as String?), written.getValue("vehicle").jsonObject.getValue("gear"))
        // EncodeDefault.NEVER: these four are left out, not written as null.
        for (key in listOf("sourceMapId", "profile", "job", "route")) assertFalse(written.containsKey(key), key)
    }

    @Test
    fun the_envelope_type_field_is_dropped_when_a_snapshot_is_written_back() {
        val snapshot = ProtocolJson.decodeFromString(TelemetrySnapshot.serializer(), snapshotJson)
        assertFalse(ProtocolJson.encodeToJsonElement(TelemetrySnapshot.serializer(), snapshot).jsonObject.containsKey("type"))
    }

    @Test
    fun route_update_optional_fields_are_left_out_when_default_and_the_line_is_always_written() {
        val route = RouteUpdate(revision = 3, status = RouteStatus.IDLE)
        val written = ProtocolJson.encodeToJsonElement(RouteUpdate.serializer(), route).jsonObject
        assertEquals(setOf("revision", "status", "line"), written.keys)
        assertEquals("[]", written.getValue("line").toString())
    }

    @Test
    fun a_stretch_without_an_exit_leaves_the_exit_out() {
        val written = ProtocolJson.encodeToJsonElement(RouteStretch.serializer(), RouteStretch(StretchKind.JUNCTION, 1, 2)).jsonObject
        assertEquals(setOf("kind", "firstPoint", "lastPoint"), written.keys)
    }

    @Test
    fun a_route_is_ready_only_when_ready_with_at_least_two_points_and_an_even_count() {
        fun route(status: RouteStatus, size: Int) = RouteUpdate(1, status, line = List(size) { it.toFloat() })
        assertTrue(route(RouteStatus.READY, 4).isReady)
        assertTrue(route(RouteStatus.READY, 6).isReady)
        assertFalse(route(RouteStatus.READY, 2).isReady)
        assertFalse(route(RouteStatus.READY, 5).isReady)
        assertFalse(route(RouteStatus.READY, 0).isReady)
        assertFalse(route(RouteStatus.IDLE, 4).isReady)
        assertFalse(route(RouteStatus.NO_ROUTE, 4).isReady)
    }

    @Test
    fun a_job_has_a_destination_when_either_the_city_or_the_company_is_named() {
        assertFalse(JobPlaces().hasDestination)
        assertFalse(JobPlaces(sourceCity = "lyon", sourceCompany = "x").hasDestination)
        assertTrue(JobPlaces(destinationCity = "lyon").hasDestination)
        assertTrue(JobPlaces(destinationCompany = "x").hasDestination)
    }

    @Test
    fun decoding_a_snapshot_event_ignores_unknown_fields_and_the_type() {
        val event = decodeStreamEvent(snapshotJson.replace("\"navigation\":{}", "\"navigation\":{},\"newThing\":1"))
        val snapshot = assertIs<StreamEvent.Snapshot>(event).snapshot
        assertEquals(5L, snapshot.sequence)
        assertEquals(12.5f, snapshot.vehicle.speedMps)
        assertNull(snapshot.position)
    }

    @Test
    fun hello_is_read_by_hand_and_needs_all_three_fields() {
        val hello = decodeStreamEvent("""{"type":"hello","schemaVersion":1,"serverId":"a","deviceId":"b"}""")
        assertEquals(StreamEvent.Hello(1, "a", "b"), hello)
        assertFailsWith<ProtocolException> { decodeStreamEvent("""{"type":"hello","schemaVersion":1,"serverId":"a"}""") }
        assertFailsWith<ProtocolException> { decodeStreamEvent("""{"type":"hello","schemaVersion":"x","serverId":"a","deviceId":"b"}""") }
    }

    @Test
    fun hello_accepts_the_schema_version_as_a_string_of_digits() {
        assertEquals(
            StreamEvent.Hello(1, "a", "b"),
            decodeStreamEvent("""{"type":"hello","schemaVersion":"1","serverId":"a","deviceId":"b"}"""),
        )
    }

    @Test
    fun bye_needs_a_reason() {
        assertEquals(StreamEvent.Bye("revoked"), decodeStreamEvent("""{"type":"bye","reason":"revoked"}"""))
        assertFailsWith<ProtocolException> { decodeStreamEvent("""{"type":"bye"}""") }
    }

    @Test
    fun an_unknown_type_is_reported_as_unknown_with_its_name_with_its_payload_ignored() {
        assertEquals(StreamEvent.Unknown("future.thing"), decodeStreamEvent("""{"type":"future.thing","payload":{"a":1}}"""))
    }

    @Test
    fun a_type_that_is_not_text_is_read_as_its_literal_content() {
        // jsonPrimitive.content: a number or null in "type" is taken as the text "5" or "null".
        assertEquals(StreamEvent.Unknown("5"), decodeStreamEvent("""{"type":5}"""))
        assertEquals(StreamEvent.Unknown("null"), decodeStreamEvent("""{"type":null}"""))
    }

    @Test
    fun QUIRK_a_type_that_is_an_object_escapes_as_an_IllegalArgumentException_not_a_ProtocolException() {
        // The type is read outside the try block. LanClient.stream only catches ProtocolException, so this
        // would escape its listener. Recorded, not endorsed: do not "fix" it during a behaviour-preserving refactor.
        assertFailsWith<IllegalArgumentException> { decodeStreamEvent("""{"type":{"a":1}}""") }
    }

    @Test
    fun the_error_message_names_the_type_of_a_malformed_known_message() {
        val error = assertFailsWith<ProtocolException> { decodeStreamEvent("""{"type":"game.status","status":1}""") }
        assertEquals("malformed 'game.status' message", error.message)
    }

    @Test
    fun the_error_messages_for_input_that_is_not_a_message() {
        assertEquals("stream message is not JSON", assertFailsWith<ProtocolException> { decodeStreamEvent("{") }.message)
        // A bare word is valid to the parser (a primitive), so it is "not an object" rather than "not JSON".
        assertEquals("stream message is not an object", assertFailsWith<ProtocolException> { decodeStreamEvent("nope") }.message)
        assertEquals("stream message is not an object", assertFailsWith<ProtocolException> { decodeStreamEvent("[]") }.message)
        assertEquals("stream message has no type", assertFailsWith<ProtocolException> { decodeStreamEvent("{}") }.message)
    }

    @Test
    fun a_route_event_decodes_with_stretches_and_stops_absent_meaning_none() {
        val event = decodeStreamEvent("""{"type":"navigation.route","revision":2,"status":"ready","line":[0,0,1,1]}""")
        val route = assertIs<StreamEvent.Route>(event).route
        assertEquals(emptyList(), route.stretches)
        assertEquals(emptyList(), route.vias)
        assertTrue(route.isReady)
        assertNull(route.destination)
    }

    @Test
    fun api_error_message_defaults_to_empty() {
        assertEquals(ApiError("unauthorized", ""), ProtocolJson.decodeFromString(ApiError.serializer(), """{"code":"unauthorized"}"""))
    }

    @Test
    fun the_error_codes_are_the_wire_strings() {
        assertEquals("unauthorized", ErrorCode.UNAUTHORIZED)
        assertEquals("pairing_rejected", ErrorCode.PAIRING_REJECTED)
        assertEquals("pairing_denied", ErrorCode.PAIRING_DENIED)
        assertEquals("pairing_unavailable", ErrorCode.PAIRING_UNAVAILABLE)
        assertEquals("too_many_devices", ErrorCode.TOO_MANY_DEVICES)
        assertEquals("bad_request", ErrorCode.BAD_REQUEST)
        assertEquals("too_many_connections", ErrorCode.TOO_MANY_CONNECTIONS)
        assertEquals("not_found", ErrorCode.NOT_FOUND)
        assertEquals("internal_error", ErrorCode.INTERNAL)
    }

    @Test
    fun a_credential_and_a_pair_request_redact_their_secret_in_toString_but_not_in_JSON() {
        val credential = Credential("dev-1", "tok-value")
        assertEquals("Credential(deviceId=dev-1, token=<redacted>)", credential.toString())
        assertTrue(ProtocolJson.encodeToString(Credential.serializer(), credential).contains("tok-value"))
        assertEquals("PairRequest(secret=<redacted>, deviceName=Tab)", PairRequest("s3", "Tab").toString())
    }

    @Test
    fun a_data_class_copy_of_a_credential_is_equal_by_value_including_the_token() {
        assertEquals(Credential("a", "t"), Credential("a", "t"))
        assertTrue(Credential("a", "t") != Credential("a", "u"))
    }

    @Test
    fun the_encoded_set_destination_body_is_x_then_z() {
        assertEquals("""{"x":1.5,"z":-2.0}""", ProtocolJson.encodeToString(SetDestination.serializer(), SetDestination(1.5, -2.0)))
    }

    @Test
    fun a_JsonObject_with_a_string_gear_is_a_protocol_error_not_a_coerced_number() {
        val bad = JsonObject(mapOf("type" to JsonPrimitive("telemetry.snapshot"), "gear" to JsonPrimitive("x")))
        assertFailsWith<ProtocolException> { decodeStreamEvent(bad.toString()) }
    }
}
