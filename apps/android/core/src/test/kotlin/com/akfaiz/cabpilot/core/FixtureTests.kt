package com.akfaiz.cabpilot.core

import java.io.ByteArrayInputStream
import java.security.cert.CertificateFactory
import java.security.cert.X509Certificate
import java.util.Base64
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNull
import kotlin.test.assertTrue
import kotlinx.serialization.KSerializer
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import com.akfaiz.cabpilot.core.data.PinMismatchException
import com.akfaiz.cabpilot.core.data.PinnedTrust
import com.akfaiz.cabpilot.core.domain.PlaceKind
import com.akfaiz.cabpilot.core.domain.PlaceList
import com.akfaiz.cabpilot.core.domain.ApiError
import com.akfaiz.cabpilot.core.domain.ControlsInput
import com.akfaiz.cabpilot.core.domain.Credential
import com.akfaiz.cabpilot.core.domain.DestinationSource
import com.akfaiz.cabpilot.core.domain.GameStatus
import com.akfaiz.cabpilot.core.domain.GameStatusReport
import com.akfaiz.cabpilot.core.domain.Guidance
import com.akfaiz.cabpilot.core.domain.LaneChoice
import com.akfaiz.cabpilot.core.domain.LaneWay
import com.akfaiz.cabpilot.core.domain.PairRequest
import com.akfaiz.cabpilot.core.domain.PairingLink
import com.akfaiz.cabpilot.core.domain.ProtocolException
import com.akfaiz.cabpilot.core.domain.ProtocolJson
import com.akfaiz.cabpilot.core.domain.NavigationMode
import com.akfaiz.cabpilot.core.domain.RouteStatus
import com.akfaiz.cabpilot.core.domain.SetNavigationMode
import com.akfaiz.cabpilot.core.domain.ServerInfo
import com.akfaiz.cabpilot.core.domain.StreamEvent
import com.akfaiz.cabpilot.core.domain.TelemetrySnapshot
import com.akfaiz.cabpilot.core.domain.Turn
import com.akfaiz.cabpilot.core.domain.decodeStreamEvent

class PairingLinkFixtureTest {
    @Test
    fun valid_links_give_the_expected_fields() {
        val cases = Fixtures.json("pairing-links.json").getValue("valid").jsonArray
        assertTrue(cases.size >= 4)
        for (case in cases) {
            val name = case.jsonObject.getValue("name").jsonPrimitive.content
            val link = PairingLink.parse(case.jsonObject.getValue("link").jsonPrimitive.content)
            val expect = case.jsonObject.getValue("expect").jsonObject
            assertEquals(expect.getValue("serverId").jsonPrimitive.content, link.serverId, name)
            assertEquals(expect.getValue("host").jsonPrimitive.content, link.host, name)
            assertEquals(expect.getValue("port").jsonPrimitive.int, link.port, name)
            assertEquals(expect.getValue("fingerprint").jsonPrimitive.content, link.pin, name)
            assertEquals(expect.getValue("secret").jsonPrimitive.content, link.secret, name)
        }
    }

    @Test
    fun invalid_links_fail_with_the_same_error_as_rust() {
        val cases = Fixtures.json("pairing-links.json").getValue("invalid").jsonArray
        assertTrue(cases.size >= 12)
        for (case in cases) {
            val name = case.jsonObject.getValue("name").jsonPrimitive.content
            val error = assertFailsWith<PairingLink.Error>(name) {
                PairingLink.parse(case.jsonObject.getValue("link").jsonPrimitive.content)
            }
            assertEquals(case.jsonObject.getValue("error").jsonPrimitive.content, error.code, name)
        }
    }

    @Test
    fun the_secret_never_appears_in_toString() {
        val case = Fixtures.json("pairing-links.json").getValue("valid").jsonArray.first().jsonObject
        val link = PairingLink.parse(case.getValue("link").jsonPrimitive.content)
        assertTrue(!link.toString().contains(link.secret))
    }
}

class CertificatePinFixtureTest {
    private val fixture = Fixtures.json("server-certificate.json")

    private fun certificate(): X509Certificate {
        val der = Base64.getDecoder().decode(fixture.getValue("certificateDerBase64").jsonPrimitive.content)
        return CertificateFactory.getInstance("X.509").generateCertificate(ByteArrayInputStream(der)) as X509Certificate
    }

    @Test
    fun kotlin_derives_the_same_pin_as_rust_from_the_same_certificate() {
        assertEquals(fixture.getValue("pin").jsonPrimitive.content, PinnedTrust.pinOf(certificate()))
    }

    @Test
    fun the_pinned_trust_manager_accepts_only_that_key() {
        val certificate = certificate()
        PinnedTrust(PinnedTrust.pinOf(certificate)).trustManager.checkServerTrusted(arrayOf(certificate), "ECDHE_ECDSA")

        val other = "A".repeat(PairingLink.PIN_LENGTH)
        val mismatch = assertFailsWith<PinMismatchException> {
            PinnedTrust(other).trustManager.checkServerTrusted(arrayOf(certificate), "ECDHE_ECDSA")
        }
        assertEquals(PinnedTrust.pinOf(certificate), mismatch.actual)
    }

    @Test
    fun an_empty_chain_and_client_certificates_are_refused() {
        val trust = PinnedTrust(fixture.getValue("pin").jsonPrimitive.content).trustManager
        assertFailsWith<java.security.cert.CertificateException> { trust.checkServerTrusted(emptyArray(), "x") }
        assertFailsWith<java.security.cert.CertificateException> { trust.checkServerTrusted(null, "x") }
        assertFailsWith<java.security.cert.CertificateException> { trust.checkClientTrusted(arrayOf(certificate()), "x") }
        assertEquals(0, trust.acceptedIssuers.size)
    }

    @Test
    fun a_pin_of_the_wrong_length_is_refused_up_front() {
        assertFailsWith<IllegalArgumentException> { PinnedTrust("short") }
    }
}

class ApiMessagesFixtureTest {
    private fun <T> roundTrip(serializer: KSerializer<T>, json: JsonObject, name: String): T {
        val value = ProtocolJson.decodeFromJsonElement(serializer, json)
        val back = ProtocolJson.encodeToJsonElement(serializer, value)
        assertTrue(semanticallyEqual(json, back), "$name: wrote back\n$back\nbut expected\n$json")
        return value
    }

    @Test
    fun every_shared_case_decodes_and_encodes_back_to_the_same_json() {
        val cases = Fixtures.json("api-messages.json").getValue("cases").jsonArray
        assertTrue(cases.size >= 10)
        for (case in cases) {
            val name = case.jsonObject.getValue("name").jsonPrimitive.content
            val json = case.jsonObject.getValue("json").jsonObject
            when (val kind = case.jsonObject.getValue("kind").jsonPrimitive.content) {
                "serverInfo" -> roundTrip(ServerInfo.serializer(), json, name)
                "credential" -> roundTrip(Credential.serializer(), json, name)
                "apiError" -> roundTrip(ApiError.serializer(), json, name)
                "gameStatus" -> roundTrip(GameStatusReport.serializer(), json, name)
                "snapshot" -> roundTrip(TelemetrySnapshot.serializer(), json, name)
                "setNavigationMode" -> roundTrip(SetNavigationMode.serializer(), json, name)
                "client" -> roundTrip(ControlsInput.serializer(), json, name)
                // Only ever read: the PC leaves out what this client would write as null.
                "placeList" -> {
                    val places = ProtocolJson.decodeFromJsonElement(PlaceList.serializer(), json).places
                    assertEquals(listOf(null, null, PlaceKind.DEALER, PlaceKind.LANDMARK), places.map { it.kind }, name)
                    assertEquals(listOf(null, "Lyon", "Lyon", "Lyon"), places.map { it.city }, name)
                    assertEquals(2900f, places[1].way?.roadM, name)
                }
                "stream" -> {
                    val event = decodeStreamEvent(json.toString())
                    assertTrue(event !is StreamEvent.Unknown, "$name decoded as unknown")
                    if (event is StreamEvent.Hello) assertTrue(event.guidance, name)
                    else json["guidance"]?.let { roundTrip(Guidance.serializer(), it.jsonObject, name) }
                }
                else -> error("unknown fixture kind $kind")
            }
        }
    }

    @Test
    fun a_snapshot_with_everything_absent_keeps_absent_as_null_not_zero() {
        val cases = Fixtures.json("api-messages.json").getValue("cases").jsonArray
        val menu = cases.first { it.jsonObject.getValue("name").jsonPrimitive.content == "snapshot with everything absent" }
        val snapshot = ProtocolJson.decodeFromJsonElement(TelemetrySnapshot.serializer(), menu.jsonObject.getValue("json"))
        assertNull(snapshot.position)
        assertNull(snapshot.vehicle.speedMps)
        assertNull(snapshot.vehicle.gear)
        assertNull(snapshot.navigation.remainingDistanceM)
        assertEquals(GameStatus.DISCONNECTED, snapshot.gameStatus)
    }

    @Test
    fun input_from_a_newer_server_is_tolerated() {
        val cases = Fixtures.json("api-messages.json").getValue("clientTolerance").jsonArray
        assertTrue(cases.size >= 4)
        for (case in cases) {
            val name = case.jsonObject.getValue("name").jsonPrimitive.content
            val json = case.jsonObject.getValue("json").jsonObject
            val expectation = case.jsonObject
            when (case.jsonObject.getValue("kind").jsonPrimitive.content) {
                "snapshot" -> {
                    val snapshot = ProtocolJson.decodeFromJsonElement(TelemetrySnapshot.serializer(), json)
                    assertEquals(expectation.getValue("expectSpeedMps").jsonPrimitive.content.toFloat(), snapshot.vehicle.speedMps, name)
                    // A warning this app does not know is left out.
                    val known = expectation["expectWarnings"]?.jsonArray?.map { it.jsonPrimitive.content }.orEmpty()
                    assertEquals(known, snapshot.warnings.map { it.wire }, name)
                }
                "gameStatus" -> {
                    val report = ProtocolJson.decodeFromJsonElement(GameStatusReport.serializer(), json)
                    expectation["expectStatus"]?.let { assertEquals(it.jsonPrimitive.content, report.status.wire, name) }
                    expectation["expectGame"]?.let { assertEquals(it.jsonPrimitive.content, report.game.wire, name) }
                }
                "stream" -> if (expectation.containsKey("expectRoute")) {
                    // A status or source this app does not know is a value, not a failure.
                    val route = (decodeStreamEvent(json.toString()) as StreamEvent.Route).route
                    assertEquals(RouteStatus.UNKNOWN, route.status, name)
                    assertEquals(NavigationMode.UNKNOWN, route.mode, name)
                    assertEquals(DestinationSource.UNKNOWN, route.destination?.source, name)
                    assertTrue(!route.isReady, name)
                } else if (expectation.containsKey("expectUnknownTurn")) {
                    val guidance = requireNotNull((decodeStreamEvent(json.toString()) as StreamEvent.Snapshot).snapshot.guidance)
                    assertEquals(listOf(Turn.UNKNOWN, Turn.UNKNOWN, Turn.UNKNOWN), listOf(guidance.turn, guidance.then?.turn, guidance.cues.single().turn), name)
                    assertEquals(listOf(LaneWay.THROUGH, LaneWay.UNKNOWN), guidance.lanes.single().ways, name)
                    assertEquals(LaneChoice.Side.UNKNOWN, guidance.laneChoice?.side, name)
                } else if (expectation.containsKey("expectControls")) {
                    val event = decodeStreamEvent(json.toString()) as StreamEvent.Controls
                    assertEquals(expectation.getValue("expectControls").jsonPrimitive.content, event.state.wire, name)
                } else {
                    val event = decodeStreamEvent(json.toString())
                    assertEquals(StreamEvent.Unknown(expectation.getValue("expectUnknownType").jsonPrimitive.content), event, name)
                }
                "placeList" -> {
                    val places = ProtocolJson.decodeFromJsonElement(PlaceList.serializer(), json).places
                    assertEquals(expectation.getValue("expectPlaceKind").jsonPrimitive.content, places.single().kind?.wire, name)
                }
                else -> error("unknown tolerance kind in $name")
            }
        }
    }

    @Test
    fun malformed_stream_messages_are_protocol_errors_not_crashes() {
        for (text in listOf("not json", "[]", "{}", """{"type":"hello"}""", """{"type":"telemetry.snapshot","sequence":"x"}""")) {
            assertFailsWith<ProtocolException>(text) { decodeStreamEvent(text) }
        }
    }

    @Test
    fun secrets_do_not_reach_toString() {
        assertTrue(!Credential("d", "cpt_secret").toString().contains("cpt_secret"))
        assertTrue(!PairRequest("topsecret", "Tablet").toString().contains("topsecret"))
    }
}

