package com.akfaiz.cabpilot.core.domain

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonPrimitive

// LAN API v1 messages. The Rust types in crates/cabpilot-protocol are the reference; both sides
// read docs/protocol/fixtures/api-messages.json in their tests.

/** Lenient on input (a newer server may add fields), explicit on output (absent means null). */
val ProtocolJson: Json = Json {
    ignoreUnknownKeys = true
    explicitNulls = true
    encodeDefaults = true
}

/** An enum that turns a value this client does not know into [unknown] instead of failing. */
abstract class FallbackEnumSerializer<E : Enum<E>>(
    name: String,
    private val values: List<E>,
    private val wire: (E) -> String,
    private val unknown: E,
) : KSerializer<E> {
    override val descriptor: SerialDescriptor = PrimitiveSerialDescriptor(name, PrimitiveKind.STRING)
    override fun serialize(encoder: Encoder, value: E) = encoder.encodeString(wire(value))
    override fun deserialize(decoder: Decoder): E {
        val text = decoder.decodeString()
        return values.firstOrNull { wire(it) == text } ?: unknown
    }
}

@Serializable
data class ServerInfo(
    val serverId: String,
    val apiMajor: Int,
    val schemaVersion: Int,
    val displayName: String,
)

@Serializable
class PairRequest(val secret: String, val deviceName: String) {
    // A pairing secret must never reach a log.
    override fun toString() = "PairRequest(secret=<redacted>, deviceName=$deviceName)"
}

@Serializable
data class Credential(val deviceId: String, val token: String) {
    // A token must never reach a log.
    override fun toString() = "Credential(deviceId=$deviceId, token=<redacted>)"
}

@Serializable
data class ApiError(val code: String, val message: String = "")

object ErrorCode {
    const val UNAUTHORIZED = "unauthorized"
    const val PAIRING_REJECTED = "pairing_rejected"
    const val PAIRING_DENIED = "pairing_denied"
    const val PAIRING_UNAVAILABLE = "pairing_unavailable"
    const val TOO_MANY_DEVICES = "too_many_devices"
    const val BAD_REQUEST = "bad_request"
    const val TOO_MANY_CONNECTIONS = "too_many_connections"
    const val TOO_MANY_DOWNLOADS = "too_many_downloads"
    const val NOT_FOUND = "not_found"
    const val CHECKPOINTS_OFF = "checkpoints_off"
    const val TOO_MANY_VIAS = "too_many_vias"
    const val TOO_MANY_REQUESTS = "too_many_requests"
    const val INTERNAL = "internal_error"
}

/**
 * A game profile: [id] is its folder name (the name as upper-case hex) and [name] what the player called it.
 * A map is built for one profile, so the profile in the game says which downloaded map to open.
 */
@Serializable
data class ProfileRef(val id: String, val name: String)

/** One message of the WebSocket stream. */
sealed interface StreamEvent {
    /** The first message. [guidance]: the snapshots tell the next turn on a route; a PC from before that does not say so. */
    data class Hello(val schemaVersion: Int, val serverId: String, val deviceId: String, val guidance: Boolean = false) : StreamEvent
    data class Snapshot(val snapshot: TelemetrySnapshot) : StreamEvent
    data class Status(val report: GameStatusReport) : StreamEvent
    data class Route(val route: RouteUpdate) : StreamEvent
    /** Whether the PC can press buttons in the game: after [Hello], and whenever it changes. */
    data class Controls(val state: ControlsState) : StreamEvent
    data class Bye(val reason: String) : StreamEvent

    /** A message type from a newer server. Skipped, never fatal. */
    data class Unknown(val type: String) : StreamEvent
}

/** Thrown for a stream message that claims a known type but is malformed. */
class ProtocolException(message: String, cause: Throwable? = null) : Exception(message, cause)

fun decodeStreamEvent(text: String): StreamEvent {
    val element: JsonElement = try {
        ProtocolJson.parseToJsonElement(text)
    } catch (error: Exception) {
        throw ProtocolException("stream message is not JSON", error)
    }
    val obj: JsonObject = (element as? JsonObject) ?: throw ProtocolException("stream message is not an object")
    val type = obj["type"]?.jsonPrimitive?.content ?: throw ProtocolException("stream message has no type")
    return try {
        when (type) {
            "hello" -> StreamEvent.Hello(
                schemaVersion = obj.getValue("schemaVersion").jsonPrimitive.content.toInt(),
                serverId = obj.getValue("serverId").jsonPrimitive.content,
                deviceId = obj.getValue("deviceId").jsonPrimitive.content,
                guidance = obj["guidance"]?.jsonPrimitive?.booleanOrNull ?: false,
            )
            "telemetry.snapshot" -> StreamEvent.Snapshot(ProtocolJson.decodeFromJsonElement(TelemetrySnapshot.serializer(), obj))
            "game.status" -> StreamEvent.Status(ProtocolJson.decodeFromJsonElement(GameStatusReport.serializer(), obj))
            "navigation.route" -> StreamEvent.Route(ProtocolJson.decodeFromJsonElement(RouteUpdate.serializer(), obj))
            "controls.status" -> StreamEvent.Controls(ControlsState.fromWire(obj.getValue("state").jsonPrimitive.content))
            "bye" -> StreamEvent.Bye(obj.getValue("reason").jsonPrimitive.content)
            else -> StreamEvent.Unknown(type)
        }
    } catch (error: ProtocolException) {
        throw error
    } catch (error: Exception) {
        throw ProtocolException("malformed '$type' message", error)
    }
}
