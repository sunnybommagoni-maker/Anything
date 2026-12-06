import CryptoKit
import Foundation

public struct DeviceIdentity {
    public let signingKey: Curve25519.Signing.PrivateKey
    public let deviceId: String
    public let fingerprintHex: String
    public let fingerprintShort: String

    public init(signingKey: Curve25519.Signing.PrivateKey = Curve25519.Signing.PrivateKey()) {
        self.signingKey = signingKey
        let pk = signingKey.publicKey.rawRepresentation
        var idHasher = SHA256()
        idHasher.update(data: Data("anything-device-id-v1".utf8))
        idHasher.update(data: pk)
        let idDigest = Data(idHasher.finalize())
        self.deviceId = idDigest.prefix(16).map { String(format: "%02x", $0) }.joined()

        let fpDigest = Data(SHA256.hash(data: pk))
        let fpHex = fpDigest.map { String(format: "%02x", $0) }.joined()
        self.fingerprintHex = fpHex
        let up = fpHex.uppercased()
        let chars = Array(up)
        self.fingerprintShort = "\(String(chars[0..<4]))-\(String(chars[4..<8]))-\(String(chars[8..<12]))-\(String(chars[12..<16]))"
    }

    public func sign(_ data: Data) throws -> Data {
        try signingKey.signature(for: data)
    }

    public static func verify(publicKey: Data, message: Data, signature: Data) -> Bool {
        guard let pk = try? Curve25519.Signing.PublicKey(rawRepresentation: publicKey) else { return false }
        return pk.isValidSignature(signature, for: message)
    }
}

public enum SecurityEngineError: Error {
    case handshakeFailed(String)
    case sessionExpired
    case invalidNonce
}

public final class AnythingCipherSession {
    public let sessionIdHex: String
    public let sasCode: String
    public let expiresAtUnixMs: Int64
    private let txKey: SymmetricKey
    private let rxKey: SymmetricKey
    private let txDir: UInt32
    private let rxDir: UInt32
    private var txCounter: UInt64 = 0
    private var rxCounter: UInt64 = 0
    private let aad = Data("anything-aead-v1".utf8)

    public init(
        sharedSecret: SharedSecret,
        transcriptHash: Data,
        isInitiator: Bool,
        expiresAtUnixMs: Int64
    ) {
        let okm = sharedSecret.hkdfDerivedSymmetricKey(
            using: SHA256.self,
            salt: transcriptHash,
            sharedInfo: Data("anything-session-keys-v1".utf8),
            outputByteCount: 84
        )
        let bytes = okm.withUnsafeBytes { Data($0) }
        let c2s = SymmetricKey(data: bytes[0..<32])
        let s2c = SymmetricKey(data: bytes[32..<64])
        let sid = bytes[64..<80]
        self.sessionIdHex = sid.map { String(format: "%02x", $0) }.joined()

        let sasBytes = Array(bytes[80..<84])
        let rawNum = (UInt32(sasBytes[0]) << 24) | (UInt32(sasBytes[1]) << 16) | (UInt32(sasBytes[2]) << 8) | UInt32(sasBytes[3])
        self.sasCode = String(format: "%06u", rawNum % 1_000_000)

        self.txKey = isInitiator ? c2s : s2c
        self.rxKey = isInitiator ? s2c : c2s
        self.txDir = isInitiator ? 0 : 1
        self.rxDir = isInitiator ? 1 : 0
        self.expiresAtUnixMs = expiresAtUnixMs
    }

    public func seal(_ plaintext: Data) throws -> Data {
        guard Int64(Date().timeIntervalSince1970 * 1000) <= expiresAtUnixMs else {
            throw SecurityEngineError.sessionExpired
        }
        let nonce = try makeNonce(dir: txDir, counter: txCounter)
        txCounter += 1
        let sealed = try ChaChaPoly.seal(plaintext, using: txKey, nonce: nonce, authenticating: aad)
        return sealed.ciphertext + sealed.tag
    }

    public func open(_ combined: Data) throws -> Data {
        guard Int64(Date().timeIntervalSince1970 * 1000) <= expiresAtUnixMs else {
            throw SecurityEngineError.sessionExpired
        }
        guard combined.count >= 16 else { throw SecurityEngineError.handshakeFailed("Ciphertext too short") }
        let nonce = try makeNonce(dir: rxDir, counter: rxCounter)
        rxCounter += 1
        let ct = combined.dropLast(16)
        let tag = combined.suffix(16)
        let box = try ChaChaPoly.SealedBox(nonce: nonce, ciphertext: ct, tag: tag)
        return try ChaChaPoly.open(box, using: rxKey, authenticating: aad)
    }

    private func makeNonce(dir: UInt32, counter: UInt64) throws -> ChaChaPoly.Nonce {
        var data = Data(capacity: 12)
        var d = dir.littleEndian
        var c = counter.littleEndian
        data.append(Data(bytes: &d, count: 4))
        data.append(Data(bytes: &c, count: 8))
        return try ChaChaPoly.Nonce(data: data)
    }
}
