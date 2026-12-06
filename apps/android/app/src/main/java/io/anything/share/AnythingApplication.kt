package io.anything.share

import android.app.Application
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import io.anything.share.discovery.DiscoveredPeer
import io.anything.share.discovery.NsdDiscoveryManager
import io.anything.share.protocol.AnythingWire
import io.anything.share.protocol.ControlMessage
import io.anything.share.protocol.DeviceAnnouncement
import io.anything.share.protocol.PairingPayload
import io.anything.share.protocol.PairingUriCodec
import io.anything.share.protocol.Platform
import io.anything.share.protocol.WirePacket
import io.anything.share.security.DeviceIdentity
import io.anything.share.security.HandshakeProtocol
import io.anything.share.security.PairingTokenManager
import io.anything.share.security.SecurityCrypto
import io.anything.share.security.TrustStore
import io.anything.share.transfer.AndroidRecoveryStore
import io.anything.share.transfer.AndroidTransferEngine
import io.anything.share.transfer.SafTransferAdapter
import io.anything.share.transfer.TransferForegroundService
import io.anything.share.transfer.TransferProgressUpdate
import io.anything.share.transport.AndroidRelayClient
import io.anything.share.transport.AndroidSignalingClient
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicBoolean

@Serializable
data class AndroidHistoryEntry(
    val id: String,
    val title: String,
    val peerName: String,
    val totalBytes: Long,
    val isSent: Boolean,
    val status: String,
    val savedLocation: String? = null,
    val timestampMs: Long,
)

data class AndroidTransferItemUi(
    val transferId: String,
    val title: String,
    val peerName: String,
    val isSent: Boolean,
    val bytesTransferred: Long,
    val totalBytes: Long,
    val speedBps: Double,
    val state: String, // Active, Completed, Failed, Canceled
    val error: String? = null,
    val uris: List<Uri> = emptyList(),
    val targetPeer: DiscoveredPeer? = null,
)

data class AndroidClipboardItem(
    val id: String,
    val text: String,
    val peerName: String,
    val isSent: Boolean,
    val timestampMs: Long,
)

data class PendingOfferUi(
    val offer: ControlMessage.TransferOffer,
    val sasCode: String,
    val peerFingerprintShort: String,
    val decision: CompletableDeferred<Boolean>,
)

class AnythingApplication : Application() {
    val appScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    lateinit var identity: DeviceIdentity
        private set
    val pairingManager = PairingTokenManager()
    lateinit var trustStore: TrustStore
        private set
    lateinit var recoveryStore: AndroidRecoveryStore
        private set
    lateinit var discoveryManager: NsdDiscoveryManager
        private set

    private val _peers = MutableStateFlow<List<DiscoveredPeer>>(emptyList())
    val peers: StateFlow<List<DiscoveredPeer>> = _peers

    val sharedUris = MutableStateFlow<List<Uri>>(emptyList())
    val sharedText = MutableStateFlow<String?>(null)
    val deviceName = MutableStateFlow(Build.MODEL ?: "Android Device")
    val relayUrl = MutableStateFlow("")
    val signalingUrl = MutableStateFlow("")
    val autoAcceptTrusted = MutableStateFlow(false)

    val transfers = MutableStateFlow<List<AndroidTransferItemUi>>(emptyList())
    val activeProgress = MutableStateFlow<List<TransferProgressUpdate>>(emptyList())
    val pendingOffers = MutableStateFlow<List<PendingOfferUi>>(emptyList())
    val history = MutableStateFlow<List<AndroidHistoryEntry>>(emptyList())
    val clipboardItems = MutableStateFlow<List<AndroidClipboardItem>>(emptyList())
    val alerts = MutableStateFlow<List<String>>(emptyList())
    val statusMessage = MutableStateFlow("Ready on local Wi-Fi")
    val boundPort = MutableStateFlow(AnythingWire.DEFAULT_LISTEN_PORT)

    private val cancelFlags = ConcurrentHashMap<String, AtomicBoolean>()
    private val pendingPairings = ConcurrentHashMap<String, PairingPayload>()
    private var serverSocket: ServerSocket? = null
    private var relayJob: Job? = null
    private lateinit var historyFile: File

    override fun onCreate() {
        super.onCreate()
        val prefs = getSharedPreferences("anything_prefs", Context.MODE_PRIVATE)
        val savedSeed = prefs.getString("ed25519_seed_hex", null)
        identity = if (savedSeed != null) {
            DeviceIdentity.fromSeedHex(savedSeed)
        } else {
            DeviceIdentity.generate().also {
                prefs.edit().putString("ed25519_seed_hex", it.seedHex).apply()
            }
        }
        prefs.getString("device_name", null)?.takeIf { it.isNotBlank() }?.let { deviceName.value = it }
        relayUrl.value = prefs.getString("relay_url", "") ?: ""
        signalingUrl.value = prefs.getString("signaling_url", "") ?: ""
        autoAcceptTrusted.value = prefs.getBoolean("auto_accept_trusted", false)

        trustStore = TrustStore.loadOrCreate(File(filesDir, "trust.json"))
        recoveryStore = AndroidRecoveryStore(File(filesDir, "staging"))
        historyFile = File(filesDir, "history.json")
        loadHistory()

        val initialAnn = currentAnnouncement(AnythingWire.DEFAULT_LISTEN_PORT)
        discoveryManager = NsdDiscoveryManager(this, initialAnn)
        appScope.launch {
            discoveryManager.peers.collect { discovered ->
                syncPeersList(discovered)
            }
        }
        syncPeersList(emptyList())
        startListenerAndDiscovery()
        restartRelayListener()
    }

    private fun currentAnnouncement(port: Int) = DeviceAnnouncement(
        device_id = identity.deviceId,
        display_name = deviceName.value,
        platform = Platform.ANDROID,
        listen_port = port,
        fingerprint_short = identity.fingerprintShort,
    )

    private fun syncPeersList(discovered: List<DiscoveredPeer>) {
        val byId = LinkedHashMap<String, DiscoveredPeer>()
        for (p in discovered) {
            val trusted = trustStore.list().any { it.device_id == p.deviceId }
            byId[p.deviceId] = p.copy(trusted = p.trusted || trusted)
        }
        for (tp in trustStore.list()) {
            if (tp.device_id != identity.deviceId && !byId.containsKey(tp.device_id)) {
                byId[tp.device_id] = DiscoveredPeer(
                    deviceId = tp.device_id,
                    displayName = tp.display_name,
                    platform = tp.platform,
                    fingerprintShort = tp.ed25519_pk_hex.take(16).uppercase(),
                    endpoints = emptySet(),
                    relayUrl = relayUrl.value.takeIf { it.isNotBlank() },
                    trusted = true,
                    lastSeenMs = tp.trusted_at_unix_ms,
                    sourceLabel = "Trusted",
                )
            }
        }
        _peers.value = byId.values.sortedWith(
            compareByDescending<DiscoveredPeer> { it.trusted }.thenBy { it.displayName }
        )
    }

    fun startListenerAndDiscovery() {
        appScope.launch {
            runCatching {
                val ss = runCatching { ServerSocket(AnythingWire.DEFAULT_LISTEN_PORT) }
                    .getOrElse { ServerSocket(0) }
                serverSocket = ss
                boundPort.value = ss.localPort
                discoveryManager.updateAnnouncement(currentAnnouncement(ss.localPort))
                discoveryManager.start(appScope)

                while (!ss.isClosed) {
                    val sock = ss.accept()
                    launch {
                        sock.use { s ->
                            s.tcpNoDelay = true
                            s.sendBufferSize = 512 * 1024
                            s.receiveBufferSize = 512 * 1024
                            val remoteIp = s.inetAddress?.hostAddress
                            handleIncomingStream(s.getInputStream(), s.getOutputStream(), remoteIp)
                        }
                    }
                }
            }.onFailure { err ->
                pushAlert("Listener notice: ${err.message}")
            }
        }
    }

    fun restartRelayListener() {
        relayJob?.cancel()
        val url = relayUrl.value.trim()
        if (url.isEmpty()) return
        relayJob = appScope.launch {
            val room = "device:${identity.deviceId}"
            while (isActive) {
                runCatching {
                    val conn = AndroidRelayClient.connectRoom(url, room, "responder")
                    try {
                        handleIncomingStream(conn.inputStream, conn.outputStream)
                    } finally {
                        conn.close()
                    }
                }.onFailure { err ->
                    statusMessage.value = "Relay reconnecting: ${err.message}"
                    delay(3000)
                }
                delay(200)
            }
        }
    }

    private fun handleIncomingStream(input: InputStream, output: OutputStream, remoteIp: String? = null) {
        runCatching {
            val session = HandshakeProtocol.serverHandshake(
                input,
                output,
                identity,
                deviceName.value,
                pairingManager,
                trustStore,
                localListenPort = boundPort.value,
            )
            if (remoteIp != null && !remoteIp.startsWith("127.") && !remoteIp.startsWith("169.254.")) {
                val peerPort = session.metadata.peerListenPort ?: AnythingWire.DEFAULT_LISTEN_PORT
                discoveryManager.upsertPeer(
                    session.metadata.peerDeviceId,
                    session.metadata.peerDisplayName,
                    session.metadata.peerPlatform,
                    session.metadata.peerFingerprintHex.take(16).uppercase(),
                    listOf("$remoteIp:$peerPort"),
                    "Direct",
                    trusted = trustStore.get(session.metadata.peerDeviceId) != null,
                )
            }
            if (session.metadata.pairedViaToken) {
                syncPeersList(discoveryManager.peers.value)
                pushAlert("Paired securely with ${session.metadata.peerDisplayName}")
            }

            while (true) {
                val pkt = runCatching { session.recvPacket() }.getOrNull() ?: break
                when (pkt) {
                    is WirePacket.Control -> when (val msg = pkt.message) {
                        is ControlMessage.DiagnosticPing -> {
                            session.sendControl(
                                ControlMessage.DiagnosticPong(
                                    seq = msg.seq,
                                    sent_at_ms = msg.sent_at_ms,
                                    responder_rx_ms = System.currentTimeMillis(),
                                )
                            )
                        }
                        is ControlMessage.ClipboardPush -> {
                            val trusted = trustStore.get(session.metadata.peerDeviceId)
                            val allow = trusted == null || trusted.allow_clipboard || session.metadata.pairedViaToken
                            if (allow) {
                                clipboardItems.value = listOf(
                                    AndroidClipboardItem(
                                        id = msg.clip_id,
                                        text = msg.text,
                                        peerName = msg.source_device_name,
                                        isSent = false,
                                        timestampMs = msg.timestamp_ms,
                                    )
                                ) + clipboardItems.value.take(49)
                                pushAlert("Text from ${msg.source_device_name}: ${msg.text.take(80)}")
                            }
                            session.sendControl(
                                ControlMessage.ClipboardAck(
                                    clip_id = msg.clip_id,
                                    accepted = allow,
                                    reason = if (allow) null else "Clipboard disabled for peer",
                                )
                            )
                        }
                        is ControlMessage.TransferOffer -> {
                            handleIncomingOffer(session, msg)
                            break
                        }
                        else -> {}
                    }
                    else -> {}
                }
            }
        }.onFailure { err ->
            pushAlert("Incoming connection failed: ${err.message}")
        }
    }

    private fun handleIncomingOffer(session: io.anything.share.security.EncryptedSession, offer: ControlMessage.TransferOffer) {
        val tid = offer.transfer_id
        val title = offer.items.joinToString { it.relative_path }
        upsertTransferUi(
            AndroidTransferItemUi(
                transferId = tid,
                title = title,
                peerName = session.metadata.peerDisplayName,
                isSent = false,
                bytesTransferred = 0L,
                totalBytes = offer.total_bytes,
                speedBps = 0.0,
                state = "Active",
            )
        )
        TransferForegroundService.start(this, "Receiving from ${session.metadata.peerDisplayName}", title)
        val dlRoot = File(
            Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
            "Anything"
        )
        runCatching {
            val saved = AndroidTransferEngine.receiveTransferWithOffer(
                context = this,
                session = session,
                offer = offer,
                destinationRoot = dlRoot,
                recoveryStore = recoveryStore,
                approveOffer = { incomingOffer ->
                    val trusted = trustStore.get(session.metadata.peerDeviceId)
                    if (autoAcceptTrusted.value && trusted?.auto_accept_transfers == true) {
                        return@receiveTransferWithOffer true
                    }
                    val def = CompletableDeferred<Boolean>()
                    val ui = PendingOfferUi(
                        offer = incomingOffer,
                        sasCode = session.metadata.sasCode,
                        peerFingerprintShort = session.metadata.peerFingerprintHex.take(16).uppercase(),
                        decision = def,
                    )
                    pendingOffers.value = pendingOffers.value + ui
                    kotlinx.coroutines.runBlocking { def.await() }
                },
                onProgress = { prog ->
                    upsertProgress(prog)
                    updateTransferProgress(prog.transferId, prog.bytesTransferred, prog.totalBytes, prog.speedBps)
                },
            )
            updateTransferState(tid, "Completed", null)
            appendHistory(
                AndroidHistoryEntry(
                    id = tid,
                    title = title,
                    peerName = session.metadata.peerDisplayName,
                    totalBytes = offer.total_bytes,
                    isSent = false,
                    status = "Completed",
                    savedLocation = saved.firstOrNull(),
                    timestampMs = System.currentTimeMillis(),
                )
            )
            pushAlert("Saved ${saved.size} item(s) to Downloads/Anything")
        }.onFailure { err ->
            val msg = err.message ?: "Receive failed"
            updateTransferState(tid, if (msg.contains("rejected", true)) "Rejected" else "Failed", msg)
            pushAlert("Receive error: $msg")
        }
        TransferForegroundService.stop(this)
    }

    fun refreshDiscovery() {
        discoveryManager.refreshNow(appScope)
        syncPeersList(discoveryManager.peers.value)
        statusMessage.value = "Scanning local Wi-Fi for nearby devices..."
    }

    fun saveSettings(
        newName: String,
        newRelayUrl: String,
        newSignalingUrl: String,
        newAutoAccept: Boolean,
    ) {
        val cleanName = newName.trim().ifEmpty { Build.MODEL ?: "Android Device" }
        val cleanRelay = newRelayUrl.trim()
        val cleanSig = newSignalingUrl.trim()
        deviceName.value = cleanName
        relayUrl.value = cleanRelay
        signalingUrl.value = cleanSig
        autoAcceptTrusted.value = newAutoAccept

        getSharedPreferences("anything_prefs", Context.MODE_PRIVATE).edit()
            .putString("device_name", cleanName)
            .putString("relay_url", cleanRelay)
            .putString("signaling_url", cleanSig)
            .putBoolean("auto_accept_trusted", newAutoAccept)
            .apply()

        discoveryManager.updateAnnouncement(currentAnnouncement(boundPort.value))
        restartRelayListener()
        pushAlert("Settings saved & applied")
    }

    fun issueQrUri(): PairingPayload {
        val addrs = NsdDiscoveryManager.localIpv4Addresses(boundPort.value)
        val payload = pairingManager.issuePairing(
            identity,
            deviceName.value,
            addrs,
            relayUrl = relayUrl.value.trim().takeIf { it.isNotEmpty() },
        )
        val sig = signalingUrl.value.trim()
        if (sig.isNotEmpty()) {
            val uri = PairingUriCodec.renderUri(payload)
            appScope.launch {
                runCatching { AndroidSignalingClient.registerCode(sig, payload.short_code, uri, 300) }
            }
        }
        return payload
    }

    fun pairWithCodeOrUri(rawInput: String, onDone: (Result<PairingPayload>) -> Unit) {
        val trimmed = rawInput.trim()
        if (trimmed.startsWith("anything://")) {
            val res = runCatching { pairWithUri(trimmed) }
            onDone(res)
            return
        }
        val sig = signalingUrl.value.trim()
        if (sig.isEmpty()) {
            onDone(Result.failure(IllegalStateException("Set a Signaling URL in Settings to connect with a short code, or paste the full anything://pair?... URI.")))
            return
        }
        appScope.launch {
            val res = runCatching {
                val uri = AndroidSignalingClient.lookupCode(sig, PairingUriCodec.normalizeShortCode(trimmed))
                    ?: error("Short code not found or expired")
                pairWithUri(uri)
            }
            res.onFailure { pushAlert("Pairing failed: ${it.message}") }
            onDone(res)
        }
    }

    fun pairWithUri(uri: String): PairingPayload {
        val payload = PairingUriCodec.parseUri(uri)
        require(System.currentTimeMillis() <= payload.expires_at_unix_ms) { "QR pairing expired" }
        pendingPairings[payload.device_id] = payload
        discoveryManager.upsertPeer(
            payload.device_id,
            payload.display_name,
            payload.platform,
            payload.fingerprint_hex.take(16).uppercase(),
            payload.addrs,
            "QR Pairing",
            relayUrl = payload.relay_url,
        )
        pushAlert("Ready to send/connect with ${payload.display_name}")
        return payload
    }

    fun addManualPeer(addrInput: String, displayName: String, platform: Platform) {
        val trimmed = addrInput.trim()
        if (trimmed.isEmpty()) return
        val normalized = if (trimmed.contains(':')) trimmed else "$trimmed:${AnythingWire.DEFAULT_LISTEN_PORT}"
        val id = "manual-$normalized"
        discoveryManager.upsertPeer(
            id,
            displayName.trim().ifEmpty { normalized },
            platform,
            "MANUAL-PEER",
            listOf(normalized),
            "Manual",
            relayUrl = relayUrl.value.trim().takeIf { it.isNotEmpty() },
        )
        pushAlert("Added peer $normalized")
    }

    private fun openPeerStream(peer: DiscoveredPeer): Triple<InputStream, OutputStream, () -> Unit> {
        val candidates = peer.endpoints.toList()
        var lastErr: Throwable? = null
        if (candidates.isNotEmpty()) {
            val pool = java.util.concurrent.Executors.newFixedThreadPool(minOf(candidates.size, 6))
            try {
                val ecs = java.util.concurrent.ExecutorCompletionService<Socket?>(pool)
                for (ep in candidates) {
                    ecs.submit {
                        val host = ep.substringBeforeLast(':')
                        val port = ep.substringAfterLast(':').toIntOrNull() ?: AnythingWire.DEFAULT_LISTEN_PORT
                        val sock = Socket()
                        try {
                            sock.connect(InetSocketAddress(host, port), 1800)
                            sock.tcpNoDelay = true
                            sock.sendBufferSize = 512 * 1024
                            sock.receiveBufferSize = 512 * 1024
                            sock
                        } catch (t: Throwable) {
                            lastErr = t
                            runCatching { sock.close() }
                            null
                        }
                    }
                }
                for (i in candidates.indices) {
                    val connected = runCatching { ecs.take().get() }.getOrNull()
                    if (connected != null) {
                        return Triple(connected.getInputStream(), connected.getOutputStream()) {
                            runCatching { connected.close() }
                        }
                    }
                }
            } finally {
                pool.shutdownNow()
            }
        }
        val relay = peer.relayUrl?.takeIf { it.isNotBlank() } ?: relayUrl.value.trim().takeIf { it.isNotBlank() }
        if (relay != null && !peer.deviceId.startsWith("manual-")) {
            val conn = AndroidRelayClient.connectRoom(relay, "device:${peer.deviceId}", "initiator")
            return Triple(conn.inputStream, conn.outputStream) { conn.close() }
        }
        throw IllegalStateException(
            lastErr?.message ?: "Could not reach ${peer.displayName}. If sending to Windows, check Windows Firewall or use Relay."
        )
    }

    private fun performClientHandshake(
        peer: DiscoveredPeer,
        input: InputStream,
        output: OutputStream,
        consumePairingAfter: Boolean = true,
    ): io.anything.share.security.EncryptedSession {
        val pairing = pendingPairings[peer.deviceId]
        val session = HandshakeProtocol.clientHandshake(
            input,
            output,
            identity,
            deviceName.value,
            trustStore,
            pairing,
            localListenPort = boundPort.value,
        )
        if (consumePairingAfter && session.metadata.pairedViaToken) {
            pendingPairings.remove(peer.deviceId)
        }
        if (peer.deviceId.startsWith("manual-")) {
            discoveryManager.removePeer(peer.deviceId)
            discoveryManager.upsertPeer(
                session.metadata.peerDeviceId,
                session.metadata.peerDisplayName,
                session.metadata.peerPlatform,
                session.metadata.peerFingerprintHex.take(16).uppercase(),
                peer.endpoints.toList(),
                "Verified",
                relayUrl = peer.relayUrl,
                trusted = trustStore.get(session.metadata.peerDeviceId) != null,
            )
        }
        syncPeersList(discoveryManager.peers.value)
        return session
    }

    fun sendUrisToPeer(peer: DiscoveredPeer, uris: List<Uri>) {
        if (uris.isEmpty()) return
        val tid = UUID.randomUUID().toString()
        val flag = AtomicBoolean(false)
        cancelFlags[tid] = flag
        upsertTransferUi(
            AndroidTransferItemUi(
                transferId = tid,
                title = "Preparing ${uris.size} item(s)...",
                peerName = peer.displayName,
                isSent = true,
                bytesTransferred = 0L,
                totalBytes = 0L,
                speedBps = 0.0,
                state = "Active",
                uris = uris,
                targetPeer = peer,
            )
        )
        appScope.launch {
            TransferForegroundService.start(this@AnythingApplication, "Sending to ${peer.displayName}", "Preparing files...")
            runCatching {
                val prepared = SafTransferAdapter.inspectUris(this@AnythingApplication, uris)
                if (prepared.isEmpty()) error("No readable files selected")
                val totalBytes = prepared.sumOf { it.second.size_bytes }
                val headline = prepared.joinToString { it.second.relative_path }
                upsertTransferUi(
                    AndroidTransferItemUi(
                        transferId = tid,
                        title = headline,
                        peerName = peer.displayName,
                        isSent = true,
                        bytesTransferred = 0L,
                        totalBytes = totalBytes,
                        speedBps = 0.0,
                        state = "Active",
                        uris = uris,
                        targetPeer = peer,
                    )
                )

                val (inp, out, closer) = openPeerStream(peer)
                try {
                    val session = performClientHandshake(peer, inp, out)
                    AndroidTransferEngine.sendStreamingOffer(
                        context = this@AnythingApplication,
                        session = session,
                        transferId = tid,
                        senderDeviceId = identity.deviceId,
                        senderName = deviceName.value,
                        items = prepared,
                        pausedOrCanceled = flag,
                        onProgress = { prog ->
                            upsertProgress(prog)
                            updateTransferProgress(tid, prog.bytesTransferred, prog.totalBytes, prog.speedBps)
                        },
                    )
                    updateTransferState(tid, "Completed", null)
                    appendHistory(
                        AndroidHistoryEntry(
                            id = tid,
                            title = headline,
                            peerName = session.metadata.peerDisplayName,
                            totalBytes = totalBytes,
                            isSent = true,
                            status = "Completed",
                            timestampMs = System.currentTimeMillis(),
                        )
                    )
                    pushAlert("Sent ${prepared.size} item(s) to ${session.metadata.peerDisplayName}")
                } finally {
                    closer()
                }
            }.onFailure { err ->
                val msg = err.message ?: "Transfer failed"
                updateTransferState(tid, "Failed", msg)
                pushAlert("Send failed: $msg")
            }
            TransferForegroundService.stop(this@AnythingApplication)
        }
    }

    fun retryTransfer(item: AndroidTransferItemUi) {
        val peer = item.targetPeer ?: return
        if (item.uris.isEmpty()) return
        sendUrisToPeer(peer, item.uris)
    }

    fun sendClipboardToPeer(peer: DiscoveredPeer, text: String, onDone: (Result<Unit>) -> Unit = {}) {
        if (text.isBlank()) return
        appScope.launch {
            val res = runCatching {
                val (inp, out, closer) = openPeerStream(peer)
                try {
                    val session = performClientHandshake(peer, inp, out)
                    val cid = UUID.randomUUID().toString()
                    session.sendControl(
                        ControlMessage.ClipboardPush(
                            clip_id = cid,
                            content_type = if (text.startsWith("http")) "text/uri-list" else "text/plain",
                            text = text,
                            source_device_name = deviceName.value,
                            timestamp_ms = System.currentTimeMillis(),
                        )
                    )
                    when (val pkt = session.recvPacket()) {
                        is WirePacket.Control -> when (val ack = pkt.message) {
                            is ControlMessage.ClipboardAck -> if (!ack.accepted) error(ack.reason ?: "Rejected by peer")
                            else -> error("Unexpected response")
                        }
                        else -> error("Unexpected packet")
                    }
                    clipboardItems.value = listOf(
                        AndroidClipboardItem(cid, text, peer.displayName, true, System.currentTimeMillis())
                    ) + clipboardItems.value.take(49)
                    pushAlert("Sent text snippet to ${peer.displayName}")
                } finally {
                    closer()
                }
            }
            res.onFailure { pushAlert("Text send failed: ${it.message}") }
            onDone(res)
        }
    }

    fun pingPeer(peer: DiscoveredPeer, onDone: (Result<Long>) -> Unit) {
        appScope.launch {
            val res = runCatching {
                val (inp, out, closer) = openPeerStream(peer)
                try {
                    val session = performClientHandshake(peer, inp, out, consumePairingAfter = false)
                    val t0 = System.nanoTime()
                    session.sendControl(ControlMessage.DiagnosticPing(1L, System.currentTimeMillis()))
                    val pkt = session.recvPacket()
                    require(pkt is WirePacket.Control && pkt.message is ControlMessage.DiagnosticPong) {
                        "Peer did not respond with DiagnosticPong"
                    }
                    ((System.nanoTime() - t0) / 1_000_000L).coerceAtLeast(1L)
                } finally {
                    closer()
                }
            }
            res.onSuccess { rtt -> pushAlert("${peer.displayName} reachable (${rtt} ms RTT)") }
                .onFailure { err -> pushAlert("Ping failed: ${err.message}") }
            onDone(res)
        }
    }

    fun trustPeer(peer: DiscoveredPeer, onDone: (Result<String>) -> Unit = {}) {
        appScope.launch {
            val res = runCatching {
                val (inp, out, closer) = openPeerStream(peer)
                try {
                    val session = performClientHandshake(peer, inp, out)
                    trustStore.trust(
                        session.metadata.peerPublicKey,
                        session.metadata.peerDisplayName,
                        session.metadata.peerPlatform,
                    )
                    syncPeersList(discoveryManager.peers.value)
                    session.metadata.sasCode
                } finally {
                    closer()
                }
            }
            res.onSuccess { sas -> pushAlert("Trusted ${peer.displayName} (SAS $sas)") }
                .onFailure { err -> pushAlert("Trust verification failed: ${err.message}") }
            onDone(res)
        }
    }

    fun togglePeerAutoAccept(deviceId: String, enabled: Boolean) {
        trustStore.updatePermissions(deviceId, autoAcceptTransfers = enabled)
        syncPeersList(discoveryManager.peers.value)
    }

    fun revokeTrust(deviceId: String) {
        trustStore.revoke(deviceId)
        discoveryManager.markTrusted(deviceId, false)
        syncPeersList(discoveryManager.peers.value)
    }

    fun testRemoteConnection(relayInput: String, signalingInput: String, onDone: (Result<String>) -> Unit) {
        appScope.launch {
            val res = runCatching {
                val parts = mutableListOf<String>()
                val sig = signalingInput.trim()
                if (sig.isNotEmpty()) {
                    AndroidSignalingClient.lookupCode(sig, "ANY-PING-TEST")
                    parts.add("Code server OK")
                }
                val rel = relayInput.trim()
                if (rel.isNotEmpty()) {
                    val conn = AndroidRelayClient.connectRoom(rel, "probe:${UUID.randomUUID()}", "initiator", 6000)
                    conn.close()
                    parts.add("Relay server OK")
                }
                if (parts.isEmpty()) "Enter a Relay or Code Server URL first" else parts.joinToString(" · ")
            }
            onDone(res)
        }
    }

    fun forgetPeer(deviceId: String) {
        trustStore.revoke(deviceId)
        discoveryManager.removePeer(deviceId)
        pendingPairings.remove(deviceId)
        syncPeersList(discoveryManager.peers.value)
    }

    fun pauseTransfer(transferId: String) {
        cancelFlags[transferId]?.set(true)
        updateTransferState(transferId, "Canceled", "Canceled by user")
    }

    fun decideIncoming(transferId: String, accepted: Boolean) {
        val list = pendingOffers.value
        val target = list.firstOrNull { it.offer.transfer_id == transferId }
        pendingOffers.value = list.filterNot { it.offer.transfer_id == transferId }
        target?.decision?.complete(accepted)
    }

    fun enqueueSharedUris(uris: List<Uri>) {
        sharedUris.value = (sharedUris.value + uris).distinct()
    }

    fun enqueueSharedText(text: String) {
        sharedText.value = text
    }

    fun clearHistory() {
        history.value = emptyList()
        saveHistory()
    }

    private fun appendHistory(entry: AndroidHistoryEntry) {
        history.value = (listOf(entry) + history.value).take(200)
        saveHistory()
    }

    private fun loadHistory() {
        if (!historyFile.exists()) return
        runCatching {
            history.value = AnythingWire.json.decodeFromString(historyFile.readText())
        }
    }

    private fun saveHistory() {
        runCatching {
            historyFile.writeText(AnythingWire.json.encodeToString(history.value))
        }
    }

    private fun pushAlert(msg: String) {
        statusMessage.value = msg
        alerts.value = (listOf(msg) + alerts.value).take(20)
    }

    private fun upsertProgress(prog: TransferProgressUpdate) {
        activeProgress.value = listOf(prog) + activeProgress.value.filterNot { it.transferId == prog.transferId }
    }

    private fun upsertTransferUi(item: AndroidTransferItemUi) {
        transfers.value = listOf(item) + transfers.value.filterNot { it.transferId == item.transferId }
    }

    private fun updateTransferProgress(id: String, bytes: Long, total: Long, speedBps: Double) {
        transfers.value = transfers.value.map {
            if (it.transferId == id) it.copy(bytesTransferred = bytes, totalBytes = total, speedBps = speedBps) else it
        }
    }

    private fun updateTransferState(id: String, state: String, error: String?) {
        transfers.value = transfers.value.map {
            if (it.transferId == id) it.copy(state = state, error = error) else it
        }
    }
}
