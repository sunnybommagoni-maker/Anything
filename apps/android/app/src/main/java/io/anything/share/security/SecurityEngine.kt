package io.anything.share.security

import io.anything.share.protocol.AnythingWire
import io.anything.share.protocol.ChunkFrame
import io.anything.share.protocol.ControlMessage
import io.anything.share.protocol.FrameCodec
import io.anything.share.protocol.PairingPayload
import io.anything.share.protocol.PairingUriCodec
import io.anything.share.protocol.Platform
import io.anything.share.protocol.WirePacket
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import org.bouncycastle.crypto.agreement.X25519Agreement
import org.bouncycastle.crypto.digests.Blake3Digest
import org.bouncycastle.crypto.digests.SHA256Digest
import org.bouncycastle.crypto.generators.HKDFBytesGenerator
import org.bouncycastle.crypto.modes.ChaCha20Poly1305
import org.bouncycastle.crypto.params.AEADParameters
import org.bouncycastle.crypto.params.Ed25519PrivateKeyParameters
import org.bouncycastle.crypto.params.Ed25519PublicKeyParameters
import org.bouncycastle.crypto.params.HKDFParameters
import org.bouncycastle.crypto.params.KeyParameter
import org.bouncycastle.crypto.params.X25519PrivateKeyParameters
import org.bouncycastle.crypto.params.X25519PublicKeyParameters
import org.bouncycastle.crypto.signers.Ed25519Signer
import java.io.BufferedInputStream
import java.io.BufferedOutputStream
import java.io.DataInputStream
import java.io.DataOutputStream
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

object SecurityCrypto {
    private val rng = SecureRandom()
    private val AAD_DOMAIN = "anything-aead-v1".toByteArray(StandardCharsets.US_ASCII)

    fun sha256(vararg parts: ByteArray): ByteArray {
        val md = MessageDigest.getInstance("SHA-256")
        for (p in parts) md.update(p)
        return md.digest()
    }

    fun blake3(data: ByteArray, offset: Int = 0, len: Int = data.size): ByteArray {
        val digest = Blake3Digest(256)
        digest.update(data, offset, len)
        val out = ByteArray(32)
        digest.doFinal(out, 0)
        return out
    }

    fun toHex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

    fun fromHex(hex: String): ByteArray {
        require(hex.length % 2 == 0) { "Odd hex length" }
        return ByteArray(hex.length / 2) { i ->
            hex.substring(i * 2, i * 2 + 2).toInt(16).toByte()
        }
    }

    fun deriveDeviceId(ed25519Pk: ByteArray): String {
        val digest = sha256("anything-device-id-v1".toByteArray(StandardCharsets.US_ASCII), ed25519Pk)
        return toHex(digest.copyOfRange(0, 16))
    }

    fun deriveFingerprintHex(ed25519Pk: ByteArray): String = toHex(sha256(ed25519Pk))

    fun deriveShortFingerprint(ed25519Pk: ByteArray): String {
        val up = deriveFingerprintHex(ed25519Pk).uppercase()
        return "${up.substring(0, 4)}-${up.substring(4, 8)}-${up.substring(8, 12)}-${up.substring(12, 16)}"
    }

    fun computePairingProof(secret: ByteArray, clientNonce: ByteArray, clientPk: ByteArray): ByteArray {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(secret, "HmacSHA256"))
        mac.update("anything-pair-v1".toByteArray(StandardCharsets.US_ASCII))
        mac.update(clientNonce)
        mac.update(clientPk)
        return mac.doFinal()
    }

    fun randomBytes(count: Int): ByteArray = ByteArray(count).also { rng.nextBytes(it) }

    fun aeadEncrypt(key: ByteArray, nonce: ByteArray, plaintext: ByteArray): ByteArray {
        val cipher = ChaCha20Poly1305()
        cipher.init(true, AEADParameters(KeyParameter(key), 128, nonce, AAD_DOMAIN))
        val out = ByteArray(cipher.getOutputSize(plaintext.size))
        val len = cipher.processBytes(plaintext, 0, plaintext.size, out, 0)
        cipher.doFinal(out, len)
        return out
    }

    fun aeadDecrypt(key: ByteArray, nonce: ByteArray, ciphertext: ByteArray): ByteArray {
        val cipher = ChaCha20Poly1305()
        cipher.init(false, AEADParameters(KeyParameter(key), 128, nonce, AAD_DOMAIN))
        val out = ByteArray(cipher.getOutputSize(ciphertext.size))
        val len = cipher.processBytes(ciphertext, 0, ciphertext.size, out, 0)
        cipher.doFinal(out, len)
        return out
    }
}

class DeviceIdentity(private val seed: ByteArray) {
    private val privateParams = Ed25519PrivateKeyParameters(seed, 0)
    private val publicParams = privateParams.generatePublicKey()

    val publicKeyBytes: ByteArray = publicParams.encoded
    val deviceId: String = SecurityCrypto.deriveDeviceId(publicKeyBytes)
    val fingerprintHex: String = SecurityCrypto.deriveFingerprintHex(publicKeyBytes)
    val fingerprintShort: String = SecurityCrypto.deriveShortFingerprint(publicKeyBytes)
    val seedHex: String get() = SecurityCrypto.toHex(seed)

    fun sign(message: ByteArray): ByteArray {
        val signer = Ed25519Signer()
        signer.init(true, privateParams)
        signer.update(message, 0, message.size)
        return signer.generateSignature()
    }

    companion object {
        fun generate(): DeviceIdentity = DeviceIdentity(SecurityCrypto.randomBytes(32))

        fun fromSeedHex(hex: String): DeviceIdentity = DeviceIdentity(SecurityCrypto.fromHex(hex))

        fun verify(publicKey: ByteArray, message: ByteArray, signature: ByteArray): Boolean {
            val signer = Ed25519Signer()
            signer.init(false, Ed25519PublicKeyParameters(publicKey, 0))
            signer.update(message, 0, message.size)
            return signer.verifySignature(signature)
        }
    }
}

class PairingTokenManager {
    private data class TokenEntry(
        val secret: ByteArray,
        val shortCode: String,
        val expiresAtMs: Long,
        @Volatile var used: Boolean = false,
    )

    private val active = ConcurrentHashMap<String, TokenEntry>()
    private val codeIndex = ConcurrentHashMap<String, String>()
    private val burned = ConcurrentHashMap.newKeySet<String>()

    fun issuePairing(
        identity: DeviceIdentity,
        displayName: String,
        addrs: List<String>,
        relayUrl: String? = null,
        ttlSecs: Long = 300,
    ): PairingPayload {
        val nowMs = System.currentTimeMillis()
        val exp = nowMs + ttlSecs.coerceAtLeast(15) * 1000L
        val tid = UUID.randomUUID().toString()
        val secret = SecurityCrypto.randomBytes(32)
        val alphabet = "23456789ABCDEFGHJKLMNPQRSTUVWXYZ"
        val rand = SecurityCrypto.randomBytes(8)
        val rawCode = buildString {
            for (b in rand) append(alphabet[(b.toInt() and 0xFF) % alphabet.length])
        }
        val shortCode = PairingUriCodec.normalizeShortCode(rawCode)
        val secB64 = Base64.getUrlEncoder().withoutPadding().encodeToString(secret)

        active[tid] = TokenEntry(secret, shortCode, exp)
        codeIndex[shortCode] = tid

        return PairingPayload(
            device_id = identity.deviceId,
            display_name = displayName,
            platform = Platform.ANDROID,
            fingerprint_hex = identity.fingerprintHex,
            addrs = addrs,
            relay_url = relayUrl,
            token_id = tid,
            pairing_secret_b64 = secB64,
            short_code = shortCode,
            expires_at_unix_ms = exp,
        )
    }

    @Synchronized
    fun verifyAndConsume(
        tokenOrCode: String,
        clientNonce: ByteArray,
        clientPk: ByteArray,
        proof: ByteArray,
        nowMs: Long = System.currentTimeMillis(),
    ): Boolean {
        val tid = when {
            active.containsKey(tokenOrCode) -> tokenOrCode
            else -> codeIndex[PairingUriCodec.normalizeShortCode(tokenOrCode)] ?: return false
        }
        if (burned.contains(tid)) return false
        val entry = active[tid] ?: return false
        if (entry.used || nowMs > entry.expiresAtMs) {
            active.remove(tid)
            codeIndex.remove(entry.shortCode)
            return false
        }
        val expected = SecurityCrypto.computePairingProof(entry.secret, clientNonce, clientPk)
        if (!MessageDigest.isEqual(expected, proof)) return false
        entry.used = true
        burned.add(tid)
        active.remove(tid)
        codeIndex.remove(entry.shortCode)
        return true
    }
}

@Serializable
data class TrustedPeer(
    val device_id: String,
    val ed25519_pk_hex: String,
    val display_name: String,
    val platform: Platform,
    val trusted_at_unix_ms: Long,
    var auto_accept_transfers: Boolean = false,
    var allow_clipboard: Boolean = false,
)

@Serializable
data class PersistedTrustStore(
    val version: Int = 1,
    val devices: List<TrustedPeer> = emptyList(),
)

class TrustStore(private val storageFile: File? = null) {
    private val peers = ConcurrentHashMap<String, TrustedPeer>()

    init {
        val file = storageFile
        if (file != null && file.exists()) {
            runCatching {
                val parsed = AnythingWire.json.decodeFromString<PersistedTrustStore>(file.readText())
                for (p in parsed.devices) peers[p.device_id] = p
            }
        }
    }

    private fun persist() {
        val file = storageFile ?: return
        runCatching {
            file.parentFile?.mkdirs()
            val tmp = File(file.parentFile, "${file.name}.tmp")
            val payload = PersistedTrustStore(1, list())
            tmp.writeText(AnythingWire.json.encodeToString(payload))
            if (!tmp.renameTo(file)) {
                tmp.copyTo(file, overwrite = true)
                tmp.delete()
            }
        }
    }

    fun trust(pk: ByteArray, displayName: String, platform: Platform): TrustedPeer {
        val id = SecurityCrypto.deriveDeviceId(pk)
        val pkHex = SecurityCrypto.toHex(pk)
        val existing = peers[id]
        if (existing != null && existing.ed25519_pk_hex != pkHex) {
            throw SecurityException("Peer identity key mismatch for $id")
        }
        val peer = TrustedPeer(
            device_id = id,
            ed25519_pk_hex = pkHex,
            display_name = displayName,
            platform = platform,
            trusted_at_unix_ms = existing?.trusted_at_unix_ms ?: System.currentTimeMillis(),
            auto_accept_transfers = existing?.auto_accept_transfers ?: false,
            allow_clipboard = existing?.allow_clipboard ?: false,
        )
        peers[id] = peer
        persist()
        return peer
    }

    fun get(deviceId: String): TrustedPeer? = peers[deviceId]

    fun updatePermissions(
        deviceId: String,
        autoAcceptTransfers: Boolean? = null,
        allowClipboard: Boolean? = null,
    ): TrustedPeer? {
        val cur = peers[deviceId] ?: return null
        val updated = cur.copy(
            auto_accept_transfers = autoAcceptTransfers ?: cur.auto_accept_transfers,
            allow_clipboard = allowClipboard ?: cur.allow_clipboard,
        )
        peers[deviceId] = updated
        persist()
        return updated
    }

    fun isTrusted(pk: ByteArray): Boolean {
        val id = SecurityCrypto.deriveDeviceId(pk)
        val existing = peers[id] ?: return false
        return existing.ed25519_pk_hex == SecurityCrypto.toHex(pk)
    }

    fun hasKeyMismatch(pk: ByteArray): Boolean {
        val id = SecurityCrypto.deriveDeviceId(pk)
        val existing = peers[id] ?: return false
        return existing.ed25519_pk_hex != SecurityCrypto.toHex(pk)
    }

    fun revoke(deviceId: String): Boolean {
        val removed = peers.remove(deviceId) != null
        if (removed) persist()
        return removed
    }

    fun list(): List<TrustedPeer> = peers.values.sortedBy { it.display_name }

    companion object {
        fun loadOrCreate(file: File): TrustStore = TrustStore(file).also {
            if (!file.exists()) {
                it.persist()
            }
        }
    }
}

data class SessionMetadata(
    val sessionIdHex: String,
    val peerDeviceId: String,
    val peerDisplayName: String,
    val peerPlatform: Platform,
    val peerPublicKey: ByteArray,
    val peerFingerprintHex: String,
    val sasCode: String,
    val pairedViaToken: Boolean,
    val expiresAtUnixMs: Long,
    val peerListenPort: Int? = null,
)

class EncryptedSession(
    val metadata: SessionMetadata,
    input: InputStream,
    output: OutputStream,
    txKey: ByteArray,
    private val txDirPrefix: Int,
    rxKey: ByteArray,
    private val rxDirPrefix: Int,
) {
    private val reader = DataInputStream(
        if (input is BufferedInputStream) input else BufferedInputStream(input, 512 * 1024)
    )
    private val writer = DataOutputStream(
        if (output is BufferedOutputStream) output else BufferedOutputStream(output, 1048576 + 8192)
    )
    private val txCipher = ChaCha20Poly1305()
    private val rxCipher = ChaCha20Poly1305()
    private val txKeyParam = KeyParameter(txKey)
    private val rxKeyParam = KeyParameter(rxKey)
    private var txCounter: Long = 0
    private var rxCounter: Long = 0

    @Synchronized
    fun sendControl(msg: ControlMessage) {
        sendPlain(FrameCodec.encodeControl(msg), flushNow = true)
    }

    @Synchronized
    fun sendChunk(chunk: ChunkFrame) {
        sendPlain(FrameCodec.encodeChunk(chunk), flushNow = true)
    }

    private fun sendPlain(plain: ByteArray, flushNow: Boolean) {
        require(System.currentTimeMillis() <= metadata.expiresAtUnixMs) { "Session expired" }
        val nonce = buildNonce(txDirPrefix, txCounter++)
        txCipher.init(true, AEADParameters(txKeyParam, 128, nonce, "anything-aead-v1".toByteArray(StandardCharsets.US_ASCII)))
        val ct = ByteArray(txCipher.getOutputSize(plain.size))
        val written = txCipher.processBytes(plain, 0, plain.size, ct, 0)
        txCipher.doFinal(ct, written)
        writer.writeInt(ct.size)
        writer.write(ct)
        if (flushNow) {
            writer.flush()
        }
    }

    fun recvPacket(): WirePacket {
        require(System.currentTimeMillis() <= metadata.expiresAtUnixMs) { "Session expired" }
        val len = reader.readInt()
        require(len in 1..(AnythingWire.MAX_FRAME_SIZE + 64)) { "Invalid frame length $len" }
        val ct = ByteArray(len)
        reader.readFully(ct)
        val nonce = buildNonce(rxDirPrefix, rxCounter++)
        rxCipher.init(false, AEADParameters(rxKeyParam, 128, nonce, "anything-aead-v1".toByteArray(StandardCharsets.US_ASCII)))
        val plain = ByteArray(rxCipher.getOutputSize(ct.size))
        val written = rxCipher.processBytes(ct, 0, ct.size, plain, 0)
        rxCipher.doFinal(plain, written)
        return FrameCodec.decode(plain)
    }

    private fun buildNonce(dirPrefix: Int, counter: Long): ByteArray =
        ByteBuffer.allocate(12)
            .order(ByteOrder.LITTLE_ENDIAN)
            .putInt(dirPrefix)
            .putLong(counter)
            .array()
}

object HandshakeProtocol {
    @Serializable
    private data class PeerInfo(val display_name: String, val platform: Platform, val listen_port: Int? = null)

    @Serializable
    private data class ClientHello(
        val protocol_version: Int,
        val client_identity_pk: List<Int>,
        val client_eph_pk: List<Int>,
        val client_nonce: List<Int>,
        val pairing_token_id: String? = null,
        val pairing_proof: List<Int>? = null,
        val peer_info: PeerInfo,
    )

    @Serializable
    private data class ServerHello(
        val protocol_version: Int,
        val accepted: Boolean,
        val reject_reason: String? = null,
        val server_identity_pk: List<Int>,
        val server_eph_pk: List<Int>,
        val server_nonce: List<Int>,
        val transcript_sig: List<Int>,
        val peer_info: PeerInfo,
    )

    @Serializable
    private data class ClientAuth(val transcript_sig: List<Int>)

    fun clientHandshake(
        input: InputStream,
        output: OutputStream,
        identity: DeviceIdentity,
        displayName: String,
        trustStore: TrustStore,
        pairing: PairingPayload? = null,
        sessionTtlSecs: Long = 8 * 3600,
        localListenPort: Int? = null,
    ): EncryptedSession {
        val din = DataInputStream(input)
        val dout = DataOutputStream(output)

        val ephSk = X25519PrivateKeyParameters(SecurityCrypto.randomBytes(32), 0)
        val ephPk = ephSk.generatePublicKey().encoded
        val clientNonce = SecurityCrypto.randomBytes(32)

        val (tid, proofList) = if (pairing != null) {
            val secBytes = Base64.getUrlDecoder().decode(pairing.pairing_secret_b64)
            val proof = SecurityCrypto.computePairingProof(secBytes, clientNonce, identity.publicKeyBytes)
            pairing.token_id to proof.map { it.toInt() and 0xFF }
        } else null to null

        val ch = ClientHello(
            protocol_version = AnythingWire.PROTOCOL_VERSION,
            client_identity_pk = identity.publicKeyBytes.map { it.toInt() and 0xFF },
            client_eph_pk = ephPk.map { it.toInt() and 0xFF },
            client_nonce = clientNonce.map { it.toInt() and 0xFF },
            pairing_token_id = tid,
            pairing_proof = proofList,
            peer_info = PeerInfo(displayName, Platform.ANDROID, localListenPort),
        )
        val chBytes = AnythingWire.json.encodeToString(ch).toByteArray(StandardCharsets.UTF_8)
        writeHsFrame(dout, chBytes)

        val shBytes = readHsFrame(din)
        val sh = AnythingWire.json.decodeFromString<ServerHello>(String(shBytes, StandardCharsets.UTF_8))
        require(sh.accepted) { sh.reject_reason ?: "Handshake rejected" }

        val srvPk = sh.server_identity_pk.map { it.toByte() }.toByteArray()
        val srvEph = sh.server_eph_pk.map { it.toByte() }.toByteArray()
        val srvNonce = sh.server_nonce.map { it.toByte() }.toByteArray()
        val srvSig = sh.transcript_sig.map { it.toByte() }.toByteArray()

        val srvFp = SecurityCrypto.deriveFingerprintHex(srvPk)
        if (pairing != null) {
            require(pairing.fingerprint_hex.equals(srvFp, ignoreCase = true)) {
                "QR fingerprint mismatch"
            }
        }
        if (trustStore.hasKeyMismatch(srvPk)) {
            throw SecurityException("Peer public key mismatch")
        }

        val th1 = computeTh1(chBytes, srvPk, srvEph, srvNonce)
        val srvSignedMsg = "anything-hs-srv-v1:".toByteArray(StandardCharsets.US_ASCII) + th1
        require(DeviceIdentity.verify(srvPk, srvSignedMsg, srvSig)) { "Invalid server signature" }

        val th2 = computeTh2(th1, srvSig)
        val cliSignedMsg = "anything-hs-cli-v1:".toByteArray(StandardCharsets.US_ASCII) + th2
        val cliSig = identity.sign(cliSignedMsg)
        val caBytes = AnythingWire.json.encodeToString(
            ClientAuth(cliSig.map { it.toInt() and 0xFF })
        ).toByteArray(StandardCharsets.UTF_8)
        writeHsFrame(dout, caBytes)

        val shared = computeSharedSecret(ephSk, srvEph)
        val (c2s, s2c, sid, sas) = deriveKeys(shared, th2)
        if (pairing != null) {
            trustStore.trust(srvPk, sh.peer_info.display_name, sh.peer_info.platform)
        }
        val meta = SessionMetadata(
            sessionIdHex = SecurityCrypto.toHex(sid),
            peerDeviceId = SecurityCrypto.deriveDeviceId(srvPk),
            peerDisplayName = sh.peer_info.display_name,
            peerPlatform = sh.peer_info.platform,
            peerPublicKey = srvPk,
            peerFingerprintHex = srvFp,
            sasCode = sas,
            pairedViaToken = pairing != null,
            expiresAtUnixMs = System.currentTimeMillis() + sessionTtlSecs * 1000L,
            peerListenPort = sh.peer_info.listen_port,
        )
        return EncryptedSession(meta, input, output, c2s, 0, s2c, 1)
    }

    fun serverHandshake(
        input: InputStream,
        output: OutputStream,
        identity: DeviceIdentity,
        displayName: String,
        pairingManager: PairingTokenManager,
        trustStore: TrustStore,
        sessionTtlSecs: Long = 8 * 3600,
        localListenPort: Int? = null,
    ): EncryptedSession {
        val din = DataInputStream(input)
        val dout = DataOutputStream(output)

        val chBytes = readHsFrame(din)
        val ch = AnythingWire.json.decodeFromString<ClientHello>(String(chBytes, StandardCharsets.UTF_8))
        val cliPk = ch.client_identity_pk.map { it.toByte() }.toByteArray()
        val cliEph = ch.client_eph_pk.map { it.toByte() }.toByteArray()
        val cliNonce = ch.client_nonce.map { it.toByte() }.toByteArray()

        if (trustStore.hasKeyMismatch(cliPk)) {
            throw SecurityException("Peer key mismatch")
        }

        val paired = if (ch.pairing_token_id != null && ch.pairing_proof != null) {
            val proof = ch.pairing_proof.map { it.toByte() }.toByteArray()
            require(pairingManager.verifyAndConsume(ch.pairing_token_id, cliNonce, cliPk, proof)) {
                "Pairing token invalid or expired"
            }
            true
        } else false

        val ephSk = X25519PrivateKeyParameters(SecurityCrypto.randomBytes(32), 0)
        val ephPk = ephSk.generatePublicKey().encoded
        val srvNonce = SecurityCrypto.randomBytes(32)

        val th1 = computeTh1(chBytes, identity.publicKeyBytes, ephPk, srvNonce)
        val srvSignedMsg = "anything-hs-srv-v1:".toByteArray(StandardCharsets.US_ASCII) + th1
        val srvSig = identity.sign(srvSignedMsg)

        val sh = ServerHello(
            protocol_version = AnythingWire.PROTOCOL_VERSION,
            accepted = true,
            server_identity_pk = identity.publicKeyBytes.map { it.toInt() and 0xFF },
            server_eph_pk = ephPk.map { it.toInt() and 0xFF },
            server_nonce = srvNonce.map { it.toInt() and 0xFF },
            transcript_sig = srvSig.map { it.toInt() and 0xFF },
            peer_info = PeerInfo(displayName, Platform.ANDROID, localListenPort),
        )
        writeHsFrame(dout, AnythingWire.json.encodeToString(sh).toByteArray(StandardCharsets.UTF_8))

        val caBytes = readHsFrame(din)
        val ca = AnythingWire.json.decodeFromString<ClientAuth>(String(caBytes, StandardCharsets.UTF_8))
        val cliSig = ca.transcript_sig.map { it.toByte() }.toByteArray()
        val th2 = computeTh2(th1, srvSig)
        val cliSignedMsg = "anything-hs-cli-v1:".toByteArray(StandardCharsets.US_ASCII) + th2
        require(DeviceIdentity.verify(cliPk, cliSignedMsg, cliSig)) { "Invalid client signature" }

        val shared = computeSharedSecret(ephSk, cliEph)
        val (c2s, s2c, sid, sas) = deriveKeys(shared, th2)
        if (paired) {
            trustStore.trust(cliPk, ch.peer_info.display_name, ch.peer_info.platform)
        }
        val meta = SessionMetadata(
            sessionIdHex = SecurityCrypto.toHex(sid),
            peerDeviceId = SecurityCrypto.deriveDeviceId(cliPk),
            peerDisplayName = ch.peer_info.display_name,
            peerPlatform = ch.peer_info.platform,
            peerPublicKey = cliPk,
            peerFingerprintHex = SecurityCrypto.deriveFingerprintHex(cliPk),
            sasCode = sas,
            pairedViaToken = paired,
            expiresAtUnixMs = System.currentTimeMillis() + sessionTtlSecs * 1000L,
            peerListenPort = ch.peer_info.listen_port,
        )
        return EncryptedSession(meta, input, output, s2c, 1, c2s, 0)
    }

    private fun computeSharedSecret(sk: X25519PrivateKeyParameters, remotePkBytes: ByteArray): ByteArray {
        val agreement = X25519Agreement()
        agreement.init(sk)
        val secret = ByteArray(agreement.agreementSize)
        agreement.calculateAgreement(X25519PublicKeyParameters(remotePkBytes, 0), secret, 0)
        require(secret.any { it.toInt() != 0 }) { "Non-contributory X25519 shared secret rejected" }
        return secret
    }

    private data class Keys(val c2s: ByteArray, val s2c: ByteArray, val sid: ByteArray, val sas: String)

    private fun deriveKeys(shared: ByteArray, th2: ByteArray): Keys {
        val hkdf = HKDFBytesGenerator(SHA256Digest())
        hkdf.init(HKDFParameters(shared, th2, "anything-session-keys-v1".toByteArray(StandardCharsets.US_ASCII)))
        val okm = ByteArray(84)
        hkdf.generateBytes(okm, 0, 84)
        val c2s = okm.copyOfRange(0, 32)
        val s2c = okm.copyOfRange(32, 64)
        val sid = okm.copyOfRange(64, 80)
        val num = (ByteBuffer.wrap(okm, 80, 4).order(ByteOrder.BIG_ENDIAN).int.toLong() and 0xFFFF_FFFFL) % 1_000_000L
        return Keys(c2s, s2c, sid, "%06d".format(num))
    }

    private fun computeTh1(ch: ByteArray, srvPk: ByteArray, srvEph: ByteArray, srvNonce: ByteArray): ByteArray {
        val len = ByteBuffer.allocate(4).order(ByteOrder.BIG_ENDIAN).putInt(ch.size).array()
        return SecurityCrypto.sha256(
            "anything-th1-v1".toByteArray(StandardCharsets.US_ASCII),
            len, ch, srvPk, srvEph, srvNonce,
        )
    }

    private fun computeTh2(th1: ByteArray, srvSig: ByteArray): ByteArray =
        SecurityCrypto.sha256("anything-th2-v1".toByteArray(StandardCharsets.US_ASCII), th1, srvSig)

    private fun writeHsFrame(out: DataOutputStream, bytes: ByteArray) {
        out.writeInt(bytes.size)
        out.write(bytes)
        out.flush()
    }

    private fun readHsFrame(inp: DataInputStream): ByteArray {
        val len = inp.readInt()
        require(len in 1..32_768) { "Invalid handshake length $len" }
        return ByteArray(len).also { inp.readFully(it) }
    }
}
