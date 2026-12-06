package io.anything.share.protocol

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.io.ByteArrayOutputStream
import java.net.URLDecoder
import java.net.URLEncoder
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets

object AnythingWire {
    const val PROTOCOL_VERSION: Int = 1
    const val DEFAULT_LISTEN_PORT: Int = 48720
    const val DEFAULT_DISCOVERY_UDP_PORT: Int = 48721
    const val MDNS_SERVICE_TYPE: String = "_anything._tcp."
    const val DEFAULT_CHUNK_SIZE: Int = 512 * 1024
    const val MAX_FRAME_SIZE: Int = 8 * 1024 * 1024
    const val FRAME_KIND_CONTROL: Byte = 0x01
    const val FRAME_KIND_CHUNK: Byte = 0x02
    const val CHUNK_HEADER_LEN: Int = 65

    val json = Json {
        ignoreUnknownKeys = true
        encodeDefaults = true
        classDiscriminator = "type"
    }
}

@Serializable
enum class Platform {
    @SerialName("windows") WINDOWS,
    @SerialName("android") ANDROID,
    @SerialName("linux") LINUX,
    @SerialName("macos") MACOS,
    @SerialName("ios") IOS,
    @SerialName("web") WEB,
    @SerialName("unknown") UNKNOWN;

    companion object {
        fun fromLossy(raw: String?): Platform = when (raw?.trim()?.lowercase()) {
            "windows" -> WINDOWS
            "android" -> ANDROID
            "linux" -> LINUX
            "macos", "darwin" -> MACOS
            "ios" -> IOS
            "web", "browser" -> WEB
            else -> UNKNOWN
        }
    }
}

@Serializable
enum class ConflictPolicy {
    @SerialName("rename") RENAME,
    @SerialName("overwrite") OVERWRITE,
    @SerialName("skip") SKIP,
}

@Serializable
data class DeviceCapabilities(
    val direct_tcp: Boolean = true,
    val encrypted_aead: Boolean = true,
    val chunk_resume: Boolean = true,
    val folder_transfer: Boolean = true,
    val clipboard_share: Boolean = true,
    val webrtc: Boolean = false,
    val relay: Boolean = true,
)

@Serializable
data class DeviceAnnouncement(
    val protocol_version: Int = AnythingWire.PROTOCOL_VERSION,
    val device_id: String,
    val display_name: String,
    val platform: Platform = Platform.ANDROID,
    val listen_port: Int = AnythingWire.DEFAULT_LISTEN_PORT,
    val fingerprint_short: String,
    val capabilities: DeviceCapabilities = DeviceCapabilities(),
)

@Serializable
data class TransferItemMeta(
    val item_index: Int,
    val relative_path: String,
    val size_bytes: Long,
    val chunk_size: Int,
    val chunk_count: Long,
    val blake3_hex: String,
    val mime_type: String,
    val modified_unix_ms: Long,
)

@Serializable
data class ResumeItemState(
    val item_index: Int,
    val verified_chunks_bitset_b64: String,
    val verified_bytes: Long,
    val completed: Boolean,
)

@Serializable
sealed class ControlMessage {
    @Serializable
    @SerialName("transfer_offer")
    data class TransferOffer(
        val transfer_id: String,
        val sender_device_id: String,
        val sender_name: String,
        val items: List<TransferItemMeta>,
        val total_bytes: Long,
        val requires_acceptance: Boolean = true,
        val conflict_policy: ConflictPolicy = ConflictPolicy.RENAME,
    ) : ControlMessage()

    @Serializable
    @SerialName("transfer_accept")
    data class TransferAccept(
        val transfer_id: String,
        val resume_items: List<ResumeItemState> = emptyList(),
    ) : ControlMessage()

    @Serializable
    @SerialName("transfer_reject")
    data class TransferReject(
        val transfer_id: String,
        val reason: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("chunk_ack")
    data class ChunkAck(
        val transfer_id: String,
        val item_index: Int,
        val chunk_index: Long,
        val verified: Boolean,
    ) : ControlMessage()

    @Serializable
    @SerialName("item_complete")
    data class ItemComplete(
        val transfer_id: String,
        val item_index: Int,
        val file_blake3_hex: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("transfer_complete")
    data class TransferComplete(
        val transfer_id: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("transfer_pause")
    data class TransferPause(
        val transfer_id: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("transfer_cancel")
    data class TransferCancel(
        val transfer_id: String,
        val reason: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("clipboard_push")
    data class ClipboardPush(
        val clip_id: String,
        val content_type: String,
        val text: String,
        val source_device_name: String,
        val timestamp_ms: Long,
    ) : ControlMessage()

    @Serializable
    @SerialName("clipboard_ack")
    data class ClipboardAck(
        val clip_id: String,
        val accepted: Boolean,
        val reason: String? = null,
    ) : ControlMessage()

    @Serializable
    @SerialName("diagnostic_ping")
    data class DiagnosticPing(
        val seq: Long,
        val sent_at_ms: Long,
    ) : ControlMessage()

    @Serializable
    @SerialName("diagnostic_pong")
    data class DiagnosticPong(
        val seq: Long,
        val sent_at_ms: Long,
        val responder_rx_ms: Long,
    ) : ControlMessage()

    @Serializable
    @SerialName("resume_query")
    data class ResumeQuery(
        val transfer_id: String,
    ) : ControlMessage()

    @Serializable
    @SerialName("resume_bitmap")
    data class ResumeBitmap(
        val transfer_id: String,
        val items: List<ResumeItemState>,
    ) : ControlMessage()

    @Serializable
    @SerialName("error_notice")
    data class ErrorNotice(
        val code: String,
        val message: String,
    ) : ControlMessage()
}

@Serializable
sealed class RelayEnvelope {
    @Serializable
    @SerialName("register")
    data class Register(val room_id: String, val role: String) : RelayEnvelope()

    @Serializable
    @SerialName("ready")
    data class Ready(val room_id: String) : RelayEnvelope()

    @Serializable
    @SerialName("peer_joined")
    data class PeerJoined(val room_id: String) : RelayEnvelope()

    @Serializable
    @SerialName("error")
    data class Error(val message: String) : RelayEnvelope()
}

@Serializable
sealed class SignalingEnvelope {
    @Serializable
    @SerialName("register_code")
    data class RegisterCode(val code: String, val pairing_uri: String, val ttl_secs: Long) : SignalingEnvelope()

    @Serializable
    @SerialName("code_registered")
    data class CodeRegistered(val code: String, val expires_at_unix_ms: Long) : SignalingEnvelope()

    @Serializable
    @SerialName("lookup_code")
    data class LookupCode(val code: String) : SignalingEnvelope()

    @Serializable
    @SerialName("code_resolved")
    data class CodeResolved(val code: String, val pairing_uri: String? = null) : SignalingEnvelope()

    @Serializable
    @SerialName("error")
    data class Error(val message: String) : SignalingEnvelope()
}

data class ChunkFrame(
    val transferId: ByteArray,
    val itemIndex: Int,
    val chunkIndex: Long,
    val blake3Hash: ByteArray,
    val data: ByteArray,
) {
    init {
        require(transferId.size == 16) { "transferId must be 16 bytes" }
        require(blake3Hash.size == 32) { "blake3Hash must be 32 bytes" }
    }
}

sealed class WirePacket {
    data class Control(val message: ControlMessage) : WirePacket()
    data class Chunk(val frame: ChunkFrame) : WirePacket()
}

object FrameCodec {
    fun encodeControl(msg: ControlMessage): ByteArray {
        val jsonBytes = AnythingWire.json.encodeToString(msg).toByteArray(StandardCharsets.UTF_8)
        val total = 1 + jsonBytes.size
        require(total <= AnythingWire.MAX_FRAME_SIZE) { "Control frame exceeds max size" }
        val out = ByteArray(total)
        out[0] = AnythingWire.FRAME_KIND_CONTROL
        System.arraycopy(jsonBytes, 0, out, 1, jsonBytes.size)
        return out
    }

    fun encodeChunk(chunk: ChunkFrame): ByteArray {
        val total = AnythingWire.CHUNK_HEADER_LEN + chunk.data.size
        require(total <= AnythingWire.MAX_FRAME_SIZE) { "Chunk frame exceeds max size" }
        val buf = ByteBuffer.allocate(total).order(ByteOrder.BIG_ENDIAN)
        buf.put(AnythingWire.FRAME_KIND_CHUNK)
        buf.put(chunk.transferId)
        buf.putInt(chunk.itemIndex)
        buf.putLong(chunk.chunkIndex)
        buf.put(chunk.blake3Hash)
        buf.putInt(chunk.data.size)
        buf.put(chunk.data)
        return buf.array()
    }

    fun decode(raw: ByteArray): WirePacket {
        require(raw.isNotEmpty() && raw.size <= AnythingWire.MAX_FRAME_SIZE) { "Invalid frame size" }
        return when (raw[0]) {
            AnythingWire.FRAME_KIND_CONTROL -> {
                val jsonStr = String(raw, 1, raw.size - 1, StandardCharsets.UTF_8)
                WirePacket.Control(AnythingWire.json.decodeFromString(jsonStr))
            }
            AnythingWire.FRAME_KIND_CHUNK -> {
                require(raw.size >= AnythingWire.CHUNK_HEADER_LEN) { "Truncated chunk frame" }
                val buf = ByteBuffer.wrap(raw, 1, raw.size - 1).order(ByteOrder.BIG_ENDIAN)
                val tid = ByteArray(16).also { buf.get(it) }
                val itemIndex = buf.int
                val chunkIndex = buf.long
                val hash = ByteArray(32).also { buf.get(it) }
                val dataLen = buf.int
                require(dataLen >= 0 && buf.remaining() == dataLen) { "Chunk payload length mismatch" }
                val data = ByteArray(dataLen).also { buf.get(it) }
                WirePacket.Chunk(ChunkFrame(tid, itemIndex, chunkIndex, hash, data))
            }
            else -> throw IllegalArgumentException("Unknown frame tag ${raw[0]}")
        }
    }
}

@Serializable
data class PairingPayload(
    val protocol_version: Int = AnythingWire.PROTOCOL_VERSION,
    val device_id: String,
    val display_name: String,
    val platform: Platform,
    val fingerprint_hex: String,
    val addrs: List<String>,
    val relay_url: String? = null,
    val token_id: String,
    val pairing_secret_b64: String,
    val short_code: String,
    val expires_at_unix_ms: Long,
)

object PairingUriCodec {
    fun normalizeShortCode(raw: String): String {
        val cleaned = raw.filter { it.isLetterOrDigit() }.uppercase()
        val body = if (cleaned.startsWith("ANY")) cleaned.drop(3) else cleaned
        return if (body.length == 8) {
            "ANY-${body.substring(0, 4)}-${body.substring(4)}"
        } else {
            cleaned
        }
    }

    fun renderUri(payload: PairingPayload): String {
        val parts = mutableListOf(
            "v=${payload.protocol_version}",
            "id=${enc(payload.device_id)}",
            "name=${enc(payload.display_name)}",
            "plat=${enc(payload.platform.name.lowercase())}",
            "fp=${enc(payload.fingerprint_hex)}",
            "addrs=${enc(payload.addrs.joinToString(","))}",
        )
        if (!payload.relay_url.isNullOrBlank()) {
            parts.add("relay=${enc(payload.relay_url)}")
        }
        parts.add("tid=${enc(payload.token_id)}")
        parts.add("sec=${enc(payload.pairing_secret_b64)}")
        parts.add("code=${enc(payload.short_code)}")
        parts.add("exp=${payload.expires_at_unix_ms}")
        return "anything://pair?${parts.joinToString("&")}"
    }

    fun parseUri(rawUri: String): PairingPayload {
        val trimmed = rawUri.trim()
        require(trimmed.startsWith("anything://pair?")) { "Expected anything://pair?... URI" }
        val query = trimmed.removePrefix("anything://pair?")
        val params = mutableMapOf<String, String>()
        for (pair in query.split('&')) {
            if (pair.isEmpty()) continue
            val idx = pair.indexOf('=')
            if (idx > 0) {
                val k = URLDecoder.decode(pair.substring(0, idx), "UTF-8")
                val v = URLDecoder.decode(pair.substring(idx + 1), "UTF-8")
                params[k] = v
            }
        }
        val v = params["v"]?.toIntOrNull() ?: AnythingWire.PROTOCOL_VERSION
        require(v == AnythingWire.PROTOCOL_VERSION) { "Unsupported version $v" }
        val id = params["id"]?.takeIf { it.isNotEmpty() } ?: error("Missing device id")
        val fp = params["fp"]?.takeIf { it.isNotEmpty() } ?: error("Missing fingerprint")
        val tid = params["tid"]?.takeIf { it.isNotEmpty() } ?: error("Missing token id")
        val sec = params["sec"]?.takeIf { it.isNotEmpty() } ?: error("Missing pairing secret")
        val exp = params["exp"]?.toLongOrNull() ?: error("Missing expiry")
        val addrs = (params["addrs"] ?: "").split(',').map { it.trim() }.filter { it.isNotEmpty() }
        val relay = params["relay"]?.trim()?.takeIf { it.isNotEmpty() }
        require(addrs.isNotEmpty() || relay != null) { "No reachable address or relay" }
        return PairingPayload(
            protocol_version = v,
            device_id = id,
            display_name = params["name"] ?: "Anything Device",
            platform = Platform.fromLossy(params["plat"]),
            fingerprint_hex = fp,
            addrs = addrs,
            relay_url = relay,
            token_id = tid,
            pairing_secret_b64 = sec,
            short_code = normalizeShortCode(params["code"] ?: ""),
            expires_at_unix_ms = exp,
        )
    }

    private fun enc(v: String): String = URLEncoder.encode(v, "UTF-8")
}

object PathSafety {
    private val RESERVED_WINDOWS = setOf(
        "CON", "PRN", "AUX", "NUL",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    )

    fun isReservedWindowsName(component: String): Boolean {
        val stem = component.substringBefore('.').trimEnd(' ', '.').uppercase()
        return stem in RESERVED_WINDOWS
    }

    fun sanitizeRelativePath(raw: String): String {
        require(raw.isNotEmpty() && raw.length <= 1024) { "Invalid path length" }
        require(!raw.contains('\u0000')) { "Null byte rejected" }
        require(!raw.startsWith('/') && !raw.startsWith('\\')) { "Absolute path rejected" }
        require(!(raw.length >= 2 && raw[0].isLetter() && raw[1] == ':')) { "Drive prefix rejected" }

        val segments = raw.replace('\\', '/').split('/')
        require(segments.size <= 64) { "Path depth exceeded" }
        for (seg in segments) {
            require(seg.isNotEmpty() && seg != "." && seg != "..") { "Unsafe segment '$seg' rejected" }
            require(seg.length <= 255) { "Segment exceeds 255 bytes" }
            require(!seg.endsWith('.') && !seg.endsWith(' ')) { "Trailing dot or space rejected" }
            for (ch in seg) {
                require(ch.code >= 0x20 && ch.code != 0x7f && ch !in "<>:\"|?*") {
                    "Disallowed char '$ch' rejected"
                }
            }
            require(!isReservedWindowsName(seg)) { "Reserved device filename '$seg' rejected" }
        }
        return segments.joinToString("/")
    }
}
