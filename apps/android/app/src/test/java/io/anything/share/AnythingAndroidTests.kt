package io.anything.share

import io.anything.share.protocol.ChunkFrame
import io.anything.share.protocol.ControlMessage
import io.anything.share.protocol.FrameCodec
import io.anything.share.protocol.PairingUriCodec
import io.anything.share.protocol.PathSafety
import io.anything.share.protocol.Platform
import io.anything.share.protocol.WirePacket
import io.anything.share.security.DeviceIdentity
import io.anything.share.security.HandshakeProtocol
import io.anything.share.security.PairingTokenManager
import io.anything.share.security.SecurityCrypto
import io.anything.share.security.TrustStore
import io.anything.share.transfer.VerifiedChunkBitset
import org.junit.Assert.*
import org.junit.Test
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.UUID
import kotlin.concurrent.thread

class AnythingAndroidTests {

    @Test
    fun roundtripControlAndBinaryChunkFraming() {
        val ping = ControlMessage.DiagnosticPing(seq = 77L, sent_at_ms = 1700000000000L)
        val encodedCtrl = FrameCodec.encodeControl(ping)
        val decodedCtrl = FrameCodec.decode(encodedCtrl) as WirePacket.Control
        assertEquals(ping, decodedCtrl.message)

        val tid = ByteArray(16) { 0xAB.toByte() }
        val payload = "android wire chunk test".toByteArray()
        val hash = SecurityCrypto.blake3(payload)
        val chunk = ChunkFrame(tid, itemIndex = 2, chunkIndex = 5L, blake3Hash = hash, data = payload)
        val encodedChunk = FrameCodec.encodeChunk(chunk)
        val decodedChunk = FrameCodec.decode(encodedChunk) as WirePacket.Chunk
        assertArrayEquals(tid, decodedChunk.frame.transferId)
        assertEquals(2, decodedChunk.frame.itemIndex)
        assertEquals(5L, decodedChunk.frame.chunkIndex)
        assertArrayEquals(hash, decodedChunk.frame.blake3Hash)
        assertArrayEquals(payload, decodedChunk.frame.data)
    }

    @Test
    fun pairingUriAndReplayProtection() {
        val srvId = DeviceIdentity.generate()
        val cliId = DeviceIdentity.generate()
        val mgr = PairingTokenManager()
        val payload = mgr.issuePairing(srvId, "Pixel 9", listOf("192.168.1.40:48720"), ttlSecs = 120)
        val uri = PairingUriCodec.renderUri(payload)
        val parsed = PairingUriCodec.parseUri(uri)
        assertEquals(srvId.deviceId, parsed.device_id)
        assertEquals(Platform.ANDROID, parsed.platform)

        val nonce = SecurityCrypto.randomBytes(32)
        val secBytes = java.util.Base64.getUrlDecoder().decode(parsed.pairing_secret_b64)
        val proof = SecurityCrypto.computePairingProof(secBytes, nonce, cliId.publicKeyBytes)
        assertTrue(mgr.verifyAndConsume(parsed.token_id, nonce, cliId.publicKeyBytes, proof))
        // Replay must be rejected!
        assertFalse(mgr.verifyAndConsume(parsed.token_id, nonce, cliId.publicKeyBytes, proof))
    }

    @Test
    fun pathSafetyRejectsTraversalAndReservedNames() {
        assertEquals("photos/2026/img.jpg", PathSafety.sanitizeRelativePath("photos\\2026\\img.jpg"))
        val unsafe = listOf("", "../etc/passwd", "/etc/passwd", "C:\\Windows\\win.ini", "CON", "sub/nul.txt", "bad:file")
        for (p in unsafe) {
            try {
                PathSafety.sanitizeRelativePath(p)
                fail("Expected unsafe path to be rejected: $p")
            } catch (_: IllegalArgumentException) {
                // expected
            }
        }
    }

    @Test
    fun fullEncryptedHandshakeAndResumeBitset() {
        val srvId = DeviceIdentity.generate()
        val cliId = DeviceIdentity.generate()
        val pairingMgr = PairingTokenManager()
        val pairing = pairingMgr.issuePairing(srvId, "Phone", listOf("127.0.0.1:48720"))

        ServerSocket(0, 1, InetAddress.getByName("127.0.0.1")).use { ss ->
            var srvSession: io.anything.share.security.EncryptedSession? = null
            var srvSock: Socket? = null
            val t = thread {
                val sock = ss.accept()
                srvSock = sock
                srvSession = HandshakeProtocol.serverHandshake(
                    sock.getInputStream(), sock.getOutputStream(), srvId, "Phone", pairingMgr, TrustStore(),
                    localListenPort = 48720,
                )
            }
            Socket("127.0.0.1", ss.localPort).use { cliSock ->
                val cliSession = HandshakeProtocol.clientHandshake(
                    cliSock.getInputStream(), cliSock.getOutputStream(), cliId, "Laptop", TrustStore(), pairing,
                    localListenPort = 48799,
                )
                t.join(5000)
                assertNotNull(srvSession)
                assertEquals(cliSession.metadata.sasCode, srvSession!!.metadata.sasCode)
                assertEquals(cliSession.metadata.sessionIdHex, srvSession!!.metadata.sessionIdHex)
                assertEquals(48720, cliSession.metadata.peerListenPort)
                assertEquals(48799, srvSession!!.metadata.peerListenPort)

                val clip = ControlMessage.ClipboardPush(
                    clip_id = UUID.randomUUID().toString(),
                    content_type = "text/plain",
                    text = "Encrypted Android message",
                    source_device_name = "Laptop",
                    timestamp_ms = 1234L,
                )
                cliSession.sendControl(clip)
                val recv = srvSession!!.recvPacket() as WirePacket.Control
                assertEquals(clip, recv.message)
                srvSock?.close()
            }
        }

        val bitset = VerifiedChunkBitset(10)
        bitset.markVerified(0)
        bitset.markVerified(9)
        val restored = VerifiedChunkBitset.fromBase64(10, bitset.toBase64())
        assertTrue(restored.isVerified(0))
        assertFalse(restored.isVerified(4))
        assertTrue(restored.isVerified(9))
    }

    @org.junit.Test
    fun remoteEnvelopesTrustPersistenceAndQrYuvDecode() {
        val json = io.anything.share.protocol.AnythingWire.json

        val reg: io.anything.share.protocol.RelayEnvelope =
            io.anything.share.protocol.RelayEnvelope.Register("device:abc123", "responder")
        val regJson = json.encodeToString(io.anything.share.protocol.RelayEnvelope.serializer(), reg)
        assertEquals(
            reg,
            json.decodeFromString(io.anything.share.protocol.RelayEnvelope.serializer(), regJson),
        )

        val sig: io.anything.share.protocol.SignalingEnvelope =
            io.anything.share.protocol.SignalingEnvelope.CodeResolved("ABCD-1234", "anything://pair?v=1")
        val sigJson = json.encodeToString(io.anything.share.protocol.SignalingEnvelope.serializer(), sig)
        assertEquals(
            sig,
            json.decodeFromString(io.anything.share.protocol.SignalingEnvelope.serializer(), sigJson),
        )

        val tmpDir = java.nio.file.Files.createTempDirectory("anything_android_test").toFile()
        try {
            val trustFile = java.io.File(tmpDir, "trust.json")
            val id = DeviceIdentity.generate()
            val store1 = TrustStore(trustFile)
            val peer = store1.trust(id.publicKeyBytes, "Workstation", io.anything.share.protocol.Platform.WINDOWS)
            store1.updatePermissions(peer.device_id, autoAcceptTransfers = true, allowClipboard = true)

            val store2 = TrustStore(trustFile)
            val loaded = store2.get(peer.device_id)
            assertNotNull(loaded)
            assertEquals("Workstation", loaded!!.display_name)
            assertTrue(loaded.auto_accept_transfers)
            assertTrue(loaded.allow_clipboard)

            val qrPayload = "anything://pair?v=1&d=${peer.device_id}"
            val size = 256
            val matrix = com.google.zxing.qrcode.QRCodeWriter().encode(
                qrPayload,
                com.google.zxing.BarcodeFormat.QR_CODE,
                size,
                size,
            )
            val yuv = ByteArray(size * size) { idx ->
                val x = idx % size
                val y = idx / size
                if (matrix[x, y]) 0x10.toByte() else 0xF0.toByte()
            }
            assertEquals(qrPayload, io.anything.share.qr.QrCodeHelper.decodeYuvFrame(yuv, size, size))
        } finally {
            tmpDir.deleteRecursively()
        }
    }
}
