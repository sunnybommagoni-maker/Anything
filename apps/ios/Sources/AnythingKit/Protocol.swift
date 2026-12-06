import Foundation

public struct ControlMessageEnvelope: Codable, Sendable {
    public let type: String
    public var transfer_id: String?
    public var sender_device_id: String?
    public var sender_name: String?
    public var items: [TransferItemMeta]?
    public var total_bytes: UInt64?
    public var requires_acceptance: Bool?
    public var conflict_policy: ConflictPolicy?
    public var resume_items: [ResumeItemState]?
    public var reason: String?
    public var item_index: UInt32?
    public var chunk_index: UInt64?
    public var verified: Bool?
    public var file_blake3_hex: String?
    public var clip_id: String?
    public var content_type: String?
    public var text: String?
    public var source_device_name: String?
    public var timestamp_ms: Int64?
    public var accepted: Bool?
    public var seq: UInt64?
    public var sent_at_ms: Int64?
    public var responder_rx_ms: Int64?
    public var code: String?
    public var message: String?

    public static func ping(seq: UInt64 = 1, sentAtMs: Int64) -> ControlMessageEnvelope {
        ControlMessageEnvelope(type: "diagnostic_ping", seq: seq, sent_at_ms: sentAtMs)
    }

    public static func pong(seq: UInt64, sentAtMs: Int64, rxMs: Int64) -> ControlMessageEnvelope {
        ControlMessageEnvelope(type: "diagnostic_pong", seq: seq, sent_at_ms: sentAtMs, responder_rx_ms: rxMs)
    }

    public static func transferComplete(transferId: String) -> ControlMessageEnvelope {
        ControlMessageEnvelope(type: "transfer_complete", transfer_id: transferId)
    }

    public static func transferReject(transferId: String, reason: String) -> ControlMessageEnvelope {
        ControlMessageEnvelope(type: "transfer_reject", transfer_id: transferId, reason: reason)
    }

    public init(
        type: String,
        transfer_id: String? = nil,
        sender_device_id: String? = nil,
        sender_name: String? = nil,
        items: [TransferItemMeta]? = nil,
        total_bytes: UInt64? = nil,
        requires_acceptance: Bool? = nil,
        conflict_policy: ConflictPolicy? = nil,
        resume_items: [ResumeItemState]? = nil,
        reason: String? = nil,
        item_index: UInt32? = nil,
        chunk_index: UInt64? = nil,
        verified: Bool? = nil,
        file_blake3_hex: String? = nil,
        clip_id: String? = nil,
        content_type: String? = nil,
        text: String? = nil,
        source_device_name: String? = nil,
        timestamp_ms: Int64? = nil,
        accepted: Bool? = nil,
        seq: UInt64? = nil,
        sent_at_ms: Int64? = nil,
        responder_rx_ms: Int64? = nil,
        code: String? = nil,
        message: String? = nil
    ) {
        self.type = type
        self.transfer_id = transfer_id
        self.sender_device_id = sender_device_id
        self.sender_name = sender_name
        self.items = items
        self.total_bytes = total_bytes
        self.requires_acceptance = requires_acceptance
        self.conflict_policy = conflict_policy
        self.resume_items = resume_items
        self.reason = reason
        self.item_index = item_index
        self.chunk_index = chunk_index
        self.verified = verified
        self.file_blake3_hex = file_blake3_hex
        self.clip_id = clip_id
        self.content_type = content_type
        self.text = text
        self.source_device_name = source_device_name
        self.timestamp_ms = timestamp_ms
        self.accepted = accepted
        self.seq = seq
        self.sent_at_ms = sent_at_ms
        self.responder_rx_ms = responder_rx_ms
        self.code = code
        self.message = message
    }
}

public enum AnythingWireConstants {
    public static let protocolVersion: Int = 1
    public static let defaultListenPort: UInt16 = 48720
    public static let mdnsServiceType: String = "_anything._tcp"
    public static let maxFrameSize: Int = 8 * 1024 * 1024
    public static let defaultChunkSize: Int = 512 * 1024
    public static let frameKindControl: UInt8 = 0x01
    public static let frameKindChunk: UInt8 = 0x02
    public static let chunkHeaderLen: Int = 65
}

public enum AnythingPlatform: String, Codable, Sendable {
    case windows, android, linux, macos, ios, web, unknown

    public init(lossy raw: String?) {
        switch raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "windows": self = .windows
        case "android": self = .android
        case "linux": self = .linux
        case "macos", "darwin": self = .macos
        case "ios": self = .ios
        case "web", "browser": self = .web
        default: self = .unknown
        }
    }
}

public enum ConflictPolicy: String, Codable, Sendable {
    case rename, overwrite, skip
}

public struct TransferItemMeta: Codable, Equatable, Sendable {
    public let item_index: UInt32
    public let relative_path: String
    public let size_bytes: UInt64
    public let chunk_size: UInt32
    public let chunk_count: UInt64
    public let blake3_hex: String
    public let mime_type: String
    public let modified_unix_ms: Int64
}

public struct ResumeItemState: Codable, Equatable, Sendable {
    public let item_index: UInt32
    public let verified_chunks_bitset_b64: String
    public let verified_bytes: UInt64
    public let completed: Bool
}

public struct PairingPayload: Codable, Equatable, Sendable {
    public let protocol_version: Int
    public let device_id: String
    public let display_name: String
    public let platform: AnythingPlatform
    public let fingerprint_hex: String
    public let addrs: [String]
    public let relay_url: String?
    public let token_id: String
    public let pairing_secret_b64: String
    public let short_code: String
    public let expires_at_unix_ms: Int64
}

public enum AnythingProtocolError: Error {
    case invalidPairing(String)
    case unsafePath(String)
    case malformedFrame(String)
}

public enum PathSafety {
    private static let reservedWindows: Set<String> = [
        "CON", "PRN", "AUX", "NUL",
        "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
        "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ]

    public static func sanitizeRelativePath(_ raw: String) throws -> String {
        guard !raw.isEmpty, raw.count <= 1024 else {
            throw AnythingProtocolError.unsafePath("Invalid path length")
        }
        guard !raw.contains("\0"), !raw.hasPrefix("/"), !raw.hasPrefix("\\") else {
            throw AnythingProtocolError.unsafePath("Absolute or null-byte path rejected")
        }
        if raw.count >= 2 {
            let chars = Array(raw)
            if chars[0].isLetter && chars[1] == ":" {
                throw AnythingProtocolError.unsafePath("Drive prefix rejected")
            }
        }
        let segments = raw.replacingOccurrences(of: "\\", with: "/").split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        guard segments.count <= 64 else {
            throw AnythingProtocolError.unsafePath("Path depth exceeded")
        }
        for seg in segments {
            guard !seg.isEmpty, seg != ".", seg != ".." else {
                throw AnythingProtocolError.unsafePath("Traversal segment rejected")
            }
            guard !seg.hasSuffix("."), !seg.hasSuffix(" ") else {
                throw AnythingProtocolError.unsafePath("Trailing dot or space rejected")
            }
            let disallowed = CharacterSet(charactersIn: "<>:\"|?*")
            if seg.rangeOfCharacter(from: disallowed) != nil || seg.unicodeScalars.contains(where: { $0.value < 0x20 || $0.value == 0x7f }) {
                throw AnythingProtocolError.unsafePath("Disallowed character rejected")
            }
            let stem = seg.split(separator: ".").first.map(String.init)?.trimmingCharacters(in: CharacterSet(charactersIn: " .")).uppercased() ?? ""
            if reservedWindows.contains(stem) {
                throw AnythingProtocolError.unsafePath("Reserved Windows name rejected")
            }
        }
        return segments.joined(separator: "/")
    }
}

public enum PairingUriCodec {
    public static func normalizeShortCode(_ raw: String) -> String {
        let cleaned = String(raw.unicodeScalars.filter { CharacterSet.alphanumerics.contains($0) }).uppercased()
        let body = cleaned.hasPrefix("ANY") ? String(cleaned.dropFirst(3)) : cleaned
        if body.count == 8 {
            let idx = body.index(body.startIndex, offsetBy: 4)
            return "ANY-\(body[..<idx])-\(body[idx...])"
        }
        return cleaned
    }

    public static func renderUri(_ payload: PairingPayload) -> String {
        var comps = URLComponents()
        comps.scheme = "anything"
        comps.host = "pair"
        var items = [
            URLQueryItem(name: "v", value: String(payload.protocol_version)),
            URLQueryItem(name: "id", value: payload.device_id),
            URLQueryItem(name: "name", value: payload.display_name),
            URLQueryItem(name: "plat", value: payload.platform.rawValue),
            URLQueryItem(name: "fp", value: payload.fingerprint_hex),
            URLQueryItem(name: "addrs", value: payload.addrs.joined(separator: ",")),
            URLQueryItem(name: "tid", value: payload.token_id),
            URLQueryItem(name: "sec", value: payload.pairing_secret_b64),
            URLQueryItem(name: "code", value: payload.short_code),
            URLQueryItem(name: "exp", value: String(payload.expires_at_unix_ms)),
        ]
        if let relay = payload.relay_url, !relay.isEmpty {
            items.append(URLQueryItem(name: "relay", value: relay))
        }
        comps.queryItems = items
        return comps.string ?? ""
    }

    public static func parseUri(_ raw: String) throws -> PairingPayload {
        guard let comps = URLComponents(string: raw.trimmingCharacters(in: .whitespacesAndNewlines)),
              comps.scheme == "anything", comps.host == "pair" else {
            throw AnythingProtocolError.invalidPairing("Expected anything://pair?... URI")
        }
        var dict: [String: String] = [:]
        for item in comps.queryItems ?? [] {
            if let v = item.value { dict[item.name] = v }
        }
        guard let id = dict["id"], let fp = dict["fp"], let tid = dict["tid"],
              let sec = dict["sec"], let expStr = dict["exp"], let exp = Int64(expStr) else {
            throw AnythingProtocolError.invalidPairing("Missing required pairing query parameters")
        }
        let addrs = (dict["addrs"] ?? "").split(separator: ",").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty }
        let relay = dict["relay"]?.trimmingCharacters(in: .whitespaces)
        guard !addrs.isEmpty || (relay != nil && !relay!.isEmpty) else {
            throw AnythingProtocolError.invalidPairing("No endpoints or relay URL")
        }
        return PairingPayload(
            protocol_version: Int(dict["v"] ?? "1") ?? 1,
            device_id: id,
            display_name: dict["name"] ?? "Anything Device",
            platform: AnythingPlatform(lossy: dict["plat"]),
            fingerprint_hex: fp,
            addrs: addrs,
            relay_url: relay,
            token_id: tid,
            pairing_secret_b64: sec,
            short_code: normalizeShortCode(dict["code"] ?? ""),
            expires_at_unix_ms: exp
        )
    }
}
