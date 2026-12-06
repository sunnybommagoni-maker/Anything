import CryptoKit
import XCTest
@testable import AnythingKit

final class AnythingKitTests: XCTestCase {
    func testPairingUriAndPathSafety() throws {
        let uri = "anything://pair?v=1&id=dev1&name=iPhone&plat=ios&fp=abcd&addrs=192.168.1.5:48720&tid=t1&sec=c2Vj&code=ANY-1234-5678&exp=1999999999999"
        let parsed = try PairingUriCodec.parseUri(uri)
        XCTAssertEqual(parsed.device_id, "dev1")
        XCTAssertEqual(parsed.platform, .ios)
        XCTAssertEqual(try PathSafety.sanitizeRelativePath("docs\\notes.txt"), "docs/notes.txt")
        XCTAssertThrowsError(try PathSafety.sanitizeRelativePath("../etc/passwd"))
        XCTAssertThrowsError(try PathSafety.sanitizeRelativePath("CON.txt"))
    }

    func testCryptoKitSessionSealAndOpen() throws {
        let a = Curve25519.KeyAgreement.PrivateKey()
        let b = Curve25519.KeyAgreement.PrivateKey()
        let sharedA = try a.sharedSecretFromKeyAgreement(with: b.publicKey)
        let sharedB = try b.sharedSecretFromKeyAgreement(with: a.publicKey)
        let th = Data(SHA256.hash(data: Data("transcript".utf8)))
        let exp = Int64(Date().timeIntervalSince1970 * 1000) + 60_000

        let sessA = AnythingCipherSession(sharedSecret: sharedA, transcriptHash: th, isInitiator: true, expiresAtUnixMs: exp)
        let sessB = AnythingCipherSession(sharedSecret: sharedB, transcriptHash: th, isInitiator: false, expiresAtUnixMs: exp)
        XCTAssertEqual(sessA.sasCode, sessB.sasCode)
        XCTAssertEqual(sessA.sessionIdHex, sessB.sessionIdHex)

        let msg = Data("hello iOS encrypted transfer".utf8)
        let ct = try sessA.seal(msg)
        XCTAssertEqual(try sessB.open(ct), msg)
    }
}
